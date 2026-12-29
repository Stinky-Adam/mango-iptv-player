//! Records programmes from the TV guide when they're on. Without the player, so it also works in the background and next to
//! something else that plays.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex as StdMutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicI64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use chrono::{Local, Utc};
use reqwest::{Response, header::CONTENT_TYPE};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::{
    io::AsyncWriteExt,
    process::{Child, Command},
    sync::{Mutex, Notify},
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;

use crate::{
    downloads::{self, CHANGED_EVENT},
    guide::{self, Programme},
    log::log,
    media_type,
    saved::{self, write},
    settings::{get_free_space, get_recording_folder},
    sql,
    types::{AppState, Channel, ChannelHttpHeaders, Source},
    utils::{self, DEFAULT_USER_AGENT, RECORDING_KEY, get_bin},
    vpn,
};

/// The list changed.
const SCHEDULED_EVENT: &str = "scheduled";
/// It begins soon, and something that plays has to make room.
const SOON_EVENT: &str = "scheduled-soon";
const FINISHED_EVENT: &str = "scheduled-finished";

/// Programmes don't begin and end exactly on time. In seconds.
const EARLY: i64 = 60;
const LATE: i64 = 3 * 60;
const SPARE: i64 = 60;
const CHECK_EVERY: Duration = Duration::from_secs(30);
const TRY_ROOM_EVERY: Duration = Duration::from_secs(2);
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MOST: Duration = Duration::from_secs(10);
/// A channel sends something every 10 seconds or so.
const SILENT_FOR: Duration = Duration::from_secs(25);
const SAVE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long closing the app may be held up.
const STOP_TIMEOUT: Duration = Duration::from_secs(8);
const KEEP_FREE_BYTES: u64 = 1_000_000_000;
/// Less than this is no recording.
const MIN_BYTES: u64 = 100_000;
/// The PC doesn't fall asleep by itself when something has to be recorded within this many seconds.
const STAY_AWAKE_FOR: i64 = 24 * 60 * 60;
/// How far a programme may move in a new guide, in seconds.
const MOVED_AT_MOST: i64 = 3 * 60 * 60;
const FFMPEG: &str = "ffmpeg";
/// Leaves out what is left of a bit of sound when the channel drops out. ffmpeg would stop there.
const WHOLE_SOUNDS: &str = r"noise=amount=0:drop=lt(size\,16)";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MISSED: &str = if cfg!(target_os = "macos") {
    "Missed, as the Mac was off or asleep, or Mango IPTV Player was closed"
} else {
    "Missed, as the PC was off or Mango IPTV Player was closed"
};

/// The app is closing. What isn't over yet goes on when it opens again in time.
static CLOSING: AtomicBool = AtomicBool::new(false);
static WAKE: Notify = Notify::const_new();
static ACTIVE: StdMutex<Vec<Arc<Active>>> = StdMutex::new(Vec::new());

/// One that is being recorded, or waits for a stream to do so.
struct Active {
    id: i64,
    stop: AtomicI64,
    token: CancellationToken,
    path: StdMutex<Option<PathBuf>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Scheduled {
    id: i64,
    source_id: i64,
    /// A refresh gives the channel another id, so it goes by name.
    channel_name: String,
    #[serde(skip)]
    stream_id: Option<i64>,
    image: Option<String>,
    title: String,
    start: i64,
    stop: i64,
    /// There is something of it already.
    #[serde(skip)]
    begun: bool,
    problem: Option<String>,
    /// Where it's being recorded to.
    path: Option<String>,
    /// It should be recording, but the channel hasn't opened yet.
    opening: bool,
}

#[derive(Clone, Serialize)]
struct Finished {
    title: String,
    /// Empty when there is nothing to watch.
    path: Option<String>,
    problem: Option<String>,
}

#[derive(Clone, Serialize)]
struct Soon {
    id: i64,
    title: String,
}

enum End {
    Finished,
    DiskFull,
}

fn lock<T>(mutex: &StdMutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn find_active(id: i64) -> Option<Arc<Active>> {
    lock(&ACTIVE).iter().find(|x| x.id == id).cloned()
}

pub fn is_recording_to(path: &Path) -> bool {
    lock(&ACTIVE).iter().any(|x| lock(&x.path).as_deref() == Some(path))
}

fn row_to_scheduled(row: &Row) -> rusqlite::Result<Scheduled> {
    Ok(Scheduled {
        id: row.get("id")?,
        source_id: row.get("source_id")?,
        channel_name: row.get("channel_name")?,
        stream_id: row.get("stream_id")?,
        image: row.get("image")?,
        title: row.get("title")?,
        start: row.get("start")?,
        stop: row.get("stop")?,
        begun: row.get("begun")?,
        problem: row.get("problem")?,
        path: None,
        opening: false,
    })
}

/// The first one comes first.
pub fn list() -> Result<Vec<Scheduled>> {
    let mut items = sql::get_conn()?
        .prepare("SELECT * FROM scheduled ORDER BY start, id")?
        .query_map([], row_to_scheduled)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for item in &mut items {
        let Some(active) = find_active(item.id) else { continue };
        item.path = lock(&active.path).as_ref().map(|x| x.to_string_lossy().into_owned());
        item.opening = item.path.is_none();
    }
    Ok(items)
}

pub fn add(app: &AppHandle, channel: Channel, programme: Programme) -> Result<()> {
    let source_id = channel.source_id.context("This channel isn't in a playlist")?;
    if programme.stop <= Utc::now().timestamp() {
        bail!("This has already finished");
    }
    let source = sql::get_source_from_id(source_id)?;
    let others: Vec<Scheduled> =
        list()?.into_iter().filter(|x| x.source_id == source_id && x.problem.is_none()).collect();
    if others.iter().any(|x| x.channel_name == channel.name && x.start == programme.start) {
        return Ok(());
    }
    let max = utils::get_max_with_downloads(&source);
    if let Some(other) = find_clash(&others, programme.start, programme.stop, max) {
        bail!(
            "\"{}\" is recorded at the same time, and your provider allows {}. Cancel that one first",
            other.title,
            if max == 1 { "1 stream at a time".to_string() } else { format!("{max} streams at a time") }
        );
    }
    let stream_id = crate::xtream::get_stream_id(&channel).map(|x| x as i64);
    write(|conn| {
        conn.execute(
            "INSERT INTO scheduled (source_id, channel_name, stream_id, image, title, start, stop) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![source_id, channel.name, stream_id, channel.image, programme.title, programme.start, programme.stop],
        )
    })?;
    changed(app);
    WAKE.notify_one();
    Ok(())
}

/// One of the others, when there would be more than `max` at some moment.
fn find_clash(others: &[Scheduled], start: i64, stop: i64, max: usize) -> Option<&Scheduled> {
    let during: Vec<&Scheduled> = others.iter().filter(|x| x.start < stop && x.stop > start).collect();
    // It's busiest at the moment that one of them begins.
    let moments = during.iter().map(|x| x.start.max(start));
    moments
        .map(|moment| during.iter().filter(|x| x.start <= moment && x.stop > moment).collect::<Vec<_>>())
        .find(|x| x.len() >= max)
        .and_then(|x| x.first().map(|x| **x))
}

/// What there is of it already is kept.
pub fn cancel(app: &AppHandle, id: i64) -> Result<()> {
    remove(id)?;
    if let Some(active) = find_active(id) {
        active.token.cancel();
    }
    changed(app);
    Ok(())
}

fn remove(id: i64) -> Result<()> {
    write(|conn| conn.execute("DELETE FROM scheduled WHERE id = ?", [id]))?;
    Ok(())
}

fn exists(id: i64) -> Result<bool> {
    Ok(sql::get_conn()?.prepare("SELECT 1 FROM scheduled WHERE id = ?")?.exists([id])?)
}

fn set_problem(id: i64, problem: &str) -> Result<()> {
    write(|conn| conn.execute("UPDATE scheduled SET problem = ? WHERE id = ?", params![problem, id]))?;
    Ok(())
}

fn changed(app: &AppHandle) {
    _ = app.emit(SCHEDULED_EVENT, ());
}

/// Programmes can move, such as after a match that took longer.
pub fn follow_guide(app: &AppHandle) -> Result<()> {
    for item in list()?.into_iter().filter(|x| x.problem.is_none()) {
        let Some(channel) = find_channel(&item)? else { continue };
        let Some(new) = guide::find_again(&channel, &item.title, item.start, MOVED_AT_MOST)? else { continue };
        if (new.start, new.stop) == (item.start, item.stop) {
            continue;
        }
        if let Some(active) = find_active(item.id) {
            active.stop.store(new.stop, Relaxed);
        }
        write(|conn| {
            conn.execute("UPDATE scheduled SET start = ?, stop = ? WHERE id = ?", params![new.start, new.stop, item.id])
        })?;
    }
    changed(app);
    WAKE.notify_one();
    Ok(())
}

/// Runs as long as the app does.
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let wait = match check(&app) {
                Ok(wait) => wait,
                Err(e) => {
                    log(format!("Failed to look for scheduled recordings: {e:?}"));
                    CHECK_EVERY
                }
            };
            tokio::select! {
                _ = sleep(wait) => {}
                _ = WAKE.notified() => {}
            }
        }
    });
}

/// Starts what is due. Returns how long until the next look.
fn check(app: &AppHandle) -> Result<Duration> {
    if CLOSING.load(Relaxed) {
        return Ok(CHECK_EVERY);
    }
    let now = Utc::now().timestamp();
    let mut wait = CHECK_EVERY;
    let mut awake = false;
    for item in list()?.into_iter().filter(|x| x.problem.is_none()) {
        awake |= item.start - now < STAY_AWAKE_FOR;
        if find_active(item.id).is_some() {
            continue;
        }
        if item.stop <= now {
            // It had already begun when the app closed.
            if item.begun { remove(item.id)? } else { set_problem(item.id, MISSED)? }
            changed(app);
        } else if item.start - EARLY <= now {
            begin(app, item);
        } else {
            wait = wait.min(Duration::from_secs((item.start - EARLY - now) as u64));
        }
    }
    if awake {
        stay_awake();
    }
    Ok(wait)
}

/// Starts counting again until Windows puts the PC to sleep. The screen can still go off.
#[cfg(not(target_os = "macos"))]
fn stay_awake() {
    use windows_sys::Win32::System::Power::{ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    // SAFETY: only takes a number.
    unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
}

#[cfg(target_os = "macos")]
use crate::mac_awake::has_to_record as stay_awake;

fn begin(app: &AppHandle, item: Scheduled) {
    let active = Arc::new(Active {
        id: item.id,
        stop: AtomicI64::new(item.stop),
        token: CancellationToken::new(),
        path: StdMutex::new(None),
    });
    lock(&ACTIVE).push(active.clone());
    changed(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = record(&app, &item, &active).await;
        // It counts as being recorded until this is done too.
        #[cfg(target_os = "macos")]
        {
            let path = lock(&active.path).clone().filter(|_| !CLOSING.load(Relaxed));
            if let Some(path) = path {
                let new = crate::mac_quicktime::make_mp4(path, || CLOSING.load(Relaxed)).await;
                *lock(&active.path) = Some(new);
            }
        }
        let path = lock(&active.path).take();
        lock(&ACTIVE).retain(|x| !Arc::ptr_eq(x, &active));
        if !CLOSING.load(Relaxed) || active.is_over() {
            finish(&app, &item, result, path);
        }
    });
}

fn finish(app: &AppHandle, item: &Scheduled, result: Result<End>, path: Option<PathBuf>) {
    let problem = match &result {
        Ok(End::Finished) => None,
        Ok(End::DiskFull) => Some("It stopped early, as the disk is almost full".to_string()),
        Err(e) => Some(e.to_string()),
    };
    if let Err(e) = &result {
        log(format!("A scheduled recording failed: {e:?}"));
    }
    // Cancelled before there was anything of it.
    let cancelled = path.is_none() && !exists(item.id).unwrap_or(true);
    let saved = match (&path, &problem) {
        (None, Some(problem)) => set_problem(item.id, problem),
        _ => remove(item.id),
    };
    if let Err(e) = saved {
        log(format!("Failed to save how a scheduled recording ended: {e:?}"));
    }
    changed(app);
    _ = app.emit(CHANGED_EVENT, ());
    if cancelled {
        return;
    }
    if let Some(problem) = &problem {
        notify(app, &format!("Problem with recording \"{}\"", item.title), problem);
    }
    let path = path.map(|x| x.to_string_lossy().into_owned());
    _ = app.emit(FINISHED_EVENT, Finished { title: item.title.clone(), path, problem });
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        log(format!("Failed to show a notification: {e}"));
    }
}

/// What to say before the app closes. Nothing when there is nothing to record.
pub fn get_warning() -> Option<String> {
    let now = Utc::now().timestamp();
    let items: Vec<Scheduled> = list().ok()?.into_iter().filter(|x| x.problem.is_none() && x.stop > now).collect();
    let only = "Mango IPTV Player can only record while it's running.";
    if let Some(busy) = items.iter().find(|x| x.path.is_some()) {
        return Some(format!("\"{}\" is being recorded now. {only}", busy.title));
    }
    let next = items.first()?;
    let time = utils::get_local_time(next.start).ok()?.format("%A at %H:%M");
    Some(format!("\"{}\" has to be recorded on {time}. {only}", next.title))
}

pub fn is_recording() -> bool {
    !lock(&ACTIVE).is_empty()
}

/// Resolves when everything is saved.
pub async fn stop_all() {
    CLOSING.store(true, Relaxed);
    lock(&ACTIVE).iter().for_each(|x| x.token.cancel());
    let stopped = async {
        while !lock(&ACTIVE).is_empty() {
            sleep(Duration::from_millis(50)).await;
        }
    };
    if timeout(STOP_TIMEOUT, stopped).await.is_err() {
        log("A scheduled recording took too long to stop".to_string());
    }
}

fn find_channel(item: &Scheduled) -> Result<Option<Channel>> {
    Ok(sql::get_conn()?
        .query_row(
            "SELECT * FROM channels WHERE source_id = ? AND name = ? AND media_type = ? AND url IS NOT NULL
             ORDER BY stream_id IS ? DESC, id LIMIT 1",
            params![item.source_id, item.channel_name, media_type::LIVESTREAM, item.stream_id],
            sql::row_to_channel,
        )
        .optional()?)
}

impl Active {
    /// The real end is a bit later than the guide says.
    fn is_over(&self) -> bool {
        Utc::now().timestamp() >= self.stop.load(Relaxed) + LATE
    }

    /// Waits, unless it's cancelled or over first.
    async fn wait(&self, time: Duration) {
        tokio::select! {
            _ = self.token.cancelled() => {}
            _ = sleep(time) => {}
        }
    }

    fn is_done(&self) -> bool {
        self.token.is_cancelled() || self.is_over()
    }
}

async fn record(app: &AppHandle, item: &Scheduled, active: &Arc<Active>) -> Result<End> {
    let channel = find_channel(item)?.context("This channel isn't in your playlist anymore")?;
    let source = sql::get_source_from_id(item.source_id).map_err(|_| anyhow!("Its playlist was removed"))?;
    let headers = channel.id.map(sql::get_channel_headers_by_id).transpose()?.flatten();
    let folder = get_recording_folder()?;
    std::fs::create_dir_all(&folder).context("The folder for recordings can't be found")?;
    if get_free_space(&folder).is_some_and(|free| free < KEEP_FREE_BYTES) {
        bail!("The disk is almost full, so there was no room to record this");
    }
    let key = format!("{RECORDING_KEY}{}", item.id);
    if !reserve(app, item, &source, &key, active).await? {
        return Ok(End::Finished);
    }
    let result = capture(app, item, &channel, &source, headers.as_ref(), &folder, active).await;
    _ = utils::remove_from_play_stop(app.state::<Mutex<AppState>>(), &item.source_id, &key).await;
    result
}

/// Takes one of the provider's streams. False when it was cancelled.
async fn reserve(app: &AppHandle, item: &Scheduled, source: &Source, key: &str, active: &Arc<Active>) -> Result<bool> {
    let mut told = false;
    loop {
        if active.token.is_cancelled() {
            return Ok(false);
        }
        if active.is_over() {
            bail!("Your provider had no stream to spare for this");
        }
        let now = Utc::now().timestamp();
        let state = app.state::<Mutex<AppState>>();
        // What plays gets that last minute, as the programme hasn't begun yet.
        if vpn::is_ready() && utils::reserve_recording(source, key, &active.token, now >= item.start, &state).await {
            return Ok(true);
        }
        // Others that only go on in case their programme takes longer.
        if now >= item.start {
            for other in lock(&ACTIVE).iter().filter(|x| x.id != item.id && x.stop.load(Relaxed) <= now) {
                other.token.cancel();
            }
        } else if !told && utils::is_watching(source, &state).await {
            told = true;
            _ = app.emit(SOON_EVENT, Soon { id: item.id, title: item.title.clone() });
        }
        active.wait(TRY_ROOM_EVERY).await;
    }
}

async fn capture(
    app: &AppHandle,
    item: &Scheduled,
    channel: &Channel,
    source: &Source,
    headers: Option<&ChannelHttpHeaders>,
    folder: &str,
    active: &Arc<Active>,
) -> Result<End> {
    let url = channel.url.as_deref().context("This channel has no address")?;
    vpn::check_address(url)?;
    let mut retry = RETRY_FIRST;
    // From before the first picture until the end. The provider can drop out at any moment.
    let mut first = loop {
        if active.token.is_cancelled() {
            return Ok(End::Finished);
        }
        if active.is_over() {
            bail!("The channel gave no picture");
        }
        match open(url, source, headers, active).await {
            Ok(Some(response)) => break Some(response),
            Ok(None) => continue,
            Err(e) => log(format!("A scheduled recording can't open its channel yet: {e:#}")),
        }
        active.wait(retry).await;
        retry = (retry * 2).min(RETRY_MOST);
    };
    let playlist = first.as_ref().is_some_and(is_playlist);
    loop {
        let began = Instant::now();
        let path = saved::get_free_path(Path::new(folder).join(get_name(&item.title)))?;
        let left = (active.stop.load(Relaxed) + LATE - Utc::now().timestamp()).max(1);
        let (mut ffmpeg, written) = if playlist {
            // In small parts that ffmpeg fetches itself.
            first = None;
            (start_ffmpeg(&path, left, Some((url, source, headers)))?, None)
        } else {
            let mut ffmpeg = start_ffmpeg(&path, left, None)?;
            let input = ffmpeg.stdin.take().context("ffmpeg takes no input")?;
            (ffmpeg, Some(input))
        };
        saved::add_recording(&path, &item.title, true, channel.image.as_deref())?;
        *lock(&active.path) = Some(path.clone());
        write(|conn| conn.execute("UPDATE scheduled SET begun = 1 WHERE id = ?", [item.id]))?;
        changed(app);
        _ = app.emit(CHANGED_EVENT, ());
        let end = match written {
            Some(input) => feed(input, first.take(), url, source, headers, folder, active).await,
            None => wait_for(&mut ffmpeg, folder, active).await,
        };
        if timeout(SAVE_TIMEOUT, ffmpeg.wait()).await.is_err() {
            _ = ffmpeg.kill().await;
        }
        let size = std::fs::metadata(&path).map_or(0, |x| x.len());
        if size < MIN_BYTES {
            *lock(&active.path) = None;
            _ = std::fs::remove_file(&path);
            saved::forget_recording(&path)?;
        }
        if let Some(end) = end {
            if size < MIN_BYTES && !active.token.is_cancelled() {
                bail!("The channel gave no picture");
            }
            return Ok(end);
        }
        // ffmpeg stopped by itself, so the rest goes in a new file. Slower when that happens right away.
        log("A scheduled recording goes on in a new file".to_string());
        active.wait(if began.elapsed() > RETRY_MOST { RETRY_FIRST } else { RETRY_MOST }).await;
    }
}

/// Such as "Match of the Day 2026-12-28 22-30.ts". That kind can still be watched when the PC goes off halfway, unlike mp4,
/// and can take damaged streams, unlike mkv.
fn get_name(title: &str) -> String {
    format!("{} {}.ts", saved::clean(title), Local::now().format("%Y-%m-%d %H-%M"))
}

/// Nothing when it was cancelled or over first.
async fn open(
    url: &str,
    source: &Source,
    headers: Option<&ChannelHttpHeaders>,
    active: &Active,
) -> Result<Option<Response>> {
    let client = downloads::get_client(headers, source)?;
    let response = tokio::select! {
        _ = active.token.cancelled() => return Ok(None),
        response = client.get(url).send() => response.map_err(|e| e.without_url())?,
    };
    if !response.status().is_success() {
        bail!("The provider answered with {}", response.status());
    }
    Ok(Some(response))
}

fn is_playlist(response: &Response) -> bool {
    let kind = response.headers().get(CONTENT_TYPE).and_then(|x| x.to_str().ok()).unwrap_or_default();
    kind.to_lowercase().contains("mpegurl") || response.url().path().to_lowercase().ends_with(".m3u8")
}

/// Puts what comes in, in a file. Nothing is converted. It finishes the file when the input ends, also when that's because
/// the app closed.
fn start_ffmpeg(path: &Path, seconds: i64, address: Option<(&str, &Source, Option<&ChannelHttpHeaders>)>) -> Result<Child> {
    let mut command = Command::new(get_bin(FFMPEG));
    command.args(["-hide_banner", "-loglevel", "quiet", "-n", "-fflags", "+genpts+discardcorrupt"]);
    command.args(["-analyzeduration", "10M", "-probesize", "20M"]);
    if let Some((url, source, headers)) = address {
        let agent = headers.and_then(|x| x.user_agent.as_deref()).or(source.stream_user_agent.as_deref());
        command.args(["-user_agent", agent.unwrap_or(DEFAULT_USER_AGENT)]);
        let extra = [("Origin", headers.and_then(|x| x.http_origin.as_ref())), ("Referer", headers.and_then(|x| x.referrer.as_ref()))];
        let extra: String = extra.iter().filter_map(|(name, x)| Some(format!("{name}: {}\r\n", (*x)?))).collect();
        if !extra.is_empty() {
            command.args(["-headers", &extra]);
        }
        if let Some(proxy) = vpn::get_proxy()? {
            command.args(["-http_proxy", &proxy]);
        }
        // It wouldn't notice when the app is gone. Later than the app stops it, as it begins with what is already in the list.
        command.args(["-t", &(seconds + SPARE).to_string(), "-i", url]);
    } else {
        command.args(["-i", "pipe:0"]);
    }
    command
        .args(["-map", "0:v:0?", "-map", "0:a?", "-c", "copy", "-bsf:a", WHOLE_SOUNDS])
        .args(["-max_muxing_queue_size", "4096", "-f", "mpegts"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command.spawn().context("ffmpeg can't be started")
}

/// Sends the channel to ffmpeg until it's over, and opens it again whenever it stops. Nothing when ffmpeg stopped.
async fn feed(
    mut input: tokio::process::ChildStdin,
    mut response: Option<Response>,
    url: &str,
    source: &Source,
    headers: Option<&ChannelHttpHeaders>,
    folder: &str,
    active: &Active,
) -> Option<End> {
    let mut retry = RETRY_FIRST;
    loop {
        if active.is_done() {
            return Some(End::Finished);
        }
        // Also when the VPN was turned on or off.
        let mut route = vpn::watch_changes();
        let mut stream = match response.take() {
            Some(response) => response,
            None => match open(url, source, headers, active).await {
                Ok(Some(response)) => response,
                Ok(None) => return Some(End::Finished),
                Err(e) => {
                    log(format!("A scheduled recording lost its channel: {e:#}"));
                    active.wait(retry).await;
                    retry = (retry * 2).min(RETRY_MOST);
                    continue;
                }
            },
        };
        loop {
            if is_disk_full(folder) {
                return Some(End::DiskFull);
            }
            // Ends within a second of when it should, also when nothing comes in.
            let chunk = tokio::select! {
                _ = wait_until_done(active) => return Some(End::Finished),
                _ = route.changed() => break,
                chunk = timeout(SILENT_FOR, stream.chunk()) => chunk,
            };
            let Ok(Ok(Some(chunk))) = chunk else { break };
            if input.write_all(&chunk).await.is_err() {
                return None;
            }
            retry = RETRY_FIRST;
        }
        active.wait(retry).await;
    }
}

async fn wait_until_done(active: &Active) {
    while !active.is_done() {
        active.wait(Duration::from_secs(1)).await;
    }
}

fn is_disk_full(folder: &str) -> bool {
    get_free_space(folder).is_some_and(|free| free < KEEP_FREE_BYTES)
}

/// For channels that ffmpeg fetches itself. Nothing when it stopped by itself.
async fn wait_for(ffmpeg: &mut Child, folder: &str, active: &Active) -> Option<End> {
    let mut route = vpn::watch_changes();
    let end = loop {
        if is_disk_full(folder) {
            break Some(End::DiskFull);
        }
        tokio::select! {
            _ = wait_until_done(active) => break Some(End::Finished),
            _ = route.changed() => break None,
            _ = ffmpeg.wait() => return None,
            _ = sleep(CHECK_EVERY) => {}
        }
    };
    // Its key for stopping neatly.
    if let Some(mut input) = ffmpeg.stdin.take() {
        _ = input.write_all(b"q").await;
    }
    end
}

#[cfg(test)]
mod test_scheduled {
    use super::*;

    fn item(id: i64, start: i64, stop: i64) -> Scheduled {
        Scheduled {
            id,
            source_id: 1,
            channel_name: format!("Channel {id}"),
            stream_id: None,
            image: None,
            title: format!("Programme {id}"),
            start,
            stop,
            begun: false,
            problem: None,
            path: None,
            opening: false,
        }
    }

    #[test]
    fn finds_clashes() {
        let others = [item(1, 100, 200), item(2, 150, 300), item(3, 300, 400)];
        let clash = |start, stop, max| find_clash(&others, start, stop, max).map(|x| x.id);
        assert_eq!(clash(200, 300, 1), Some(2));
        assert_eq!(clash(0, 100, 1), None, "right before");
        assert_eq!(clash(400, 500, 1), None, "right after");
        assert_eq!(clash(120, 180, 2), Some(1), "two others at once");
        assert_eq!(clash(200, 400, 2), None, "never two others at the same time");
        assert_eq!(clash(120, 180, 3), None);
    }

    #[test]
    fn names_files() {
        let name = get_name("News: 24/7?");
        assert!(name.starts_with("News 247 20") && name.ends_with(".ts"), "{name}");
    }
}
