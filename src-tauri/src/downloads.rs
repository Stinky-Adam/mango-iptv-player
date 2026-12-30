//! Downloads one thing at a time. Watching goes first: a download makes room when the provider
//! doesn't allow any more streams, and carries on afterwards. It also does when the internet
//! dropped out or the app was closed.

use crate::{
    log::log,
    saved::{self, Download},
    sql,
    types::{AppState, Channel, ChannelHttpHeaders, Source},
    utils::{self, DEFAULT_USER_AGENT, DOWNLOAD_KEY},
};
use anyhow::{Context, Result, anyhow, bail};
use reqwest::{
    Client, StatusCode,
    header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, HeaderValue, RANGE},
};
use serde::Serialize;
use std::{
    path::Path,
    sync::{Mutex as StdMutex, PoisonError},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::{
    io::{AsyncWriteExt, BufWriter},
    sync::{Mutex, Notify},
};
use tokio_util::sync::CancellationToken;

/// The list changed.
pub const CHANGED_EVENT: &str = "saved-files";
const PROGRESS_EVENT: &str = "download-progress";
const FINISHED_EVENT: &str = "download-finished";

const REPORT_EVERY: Duration = Duration::from_millis(500);
/// How often to look whether the provider has a stream to spare.
const CHECK_ROOM_EVERY: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How often in a row it may fail without getting anywhere.
const MAX_FAILURES: u32 = 8;
const RETRY_EVERY: Duration = Duration::from_secs(5);
const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
/// Counts as getting somewhere.
const PROGRESS_BYTES: u64 = 1 << 20;
const BUFFER_BYTES: usize = 1 << 20;
const DISK_FULL: i32 = 112;
/// Windows itself gets into trouble without some room.
const KEEP_FREE_BYTES: u64 = 1_000_000_000;
const NO_ROOM: &str = "There isn't enough room on this disk. Free up some space, or choose another folder";

/// For asking how large something is.
const SIZE_TIMEOUT: Duration = Duration::from_secs(10);

static WAKE: Notify = Notify::const_new();
static CURRENT: StdMutex<Option<(i64, CancellationToken)>> = StdMutex::new(None);

#[derive(Clone, Serialize)]
struct Progress {
    id: i64,
    received: u64,
    total: Option<u64>,
    /// Bytes per second.
    speed: f64,
    /// Waiting until the provider has a stream to spare.
    paused: bool,
}

#[derive(Clone, Serialize)]
struct Finished {
    title: String,
    path: String,
    problem: Option<String>,
    /// How many are still to come.
    left: i64,
}

enum Outcome {
    Done,
    /// Cancelled, or making room for something to watch.
    Stopped,
}

/// Trying again won't help.
#[derive(Debug)]
struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Refused {}

fn current() -> std::sync::MutexGuard<'static, Option<(i64, CancellationToken)>> {
    CURRENT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs as long as the app does.
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            match saved::get_next_download() {
                Ok(Some(download)) => work(&app, download).await,
                Ok(None) => WAKE.notified().await,
                Err(e) => {
                    log(format!("Failed to look for downloads: {e:?}"));
                    tokio::time::sleep(MAX_RETRY_WAIT).await;
                }
            }
        }
    });
}

pub fn wake(app: &AppHandle) {
    WAKE.notify_one();
    _ = app.emit(CHANGED_EVENT, ());
}

pub fn cancel(app: &AppHandle, ids: Vec<i64>) -> Result<()> {
    let busy = current().clone();
    saved::cancel_downloads(&ids, busy.as_ref().map(|(id, _)| *id))?;
    if let Some((_, token)) = busy.filter(|(id, _)| ids.contains(id)) {
        token.cancel();
    }
    wake(app);
    Ok(())
}

/// Carries on over the new connection.
pub fn reconnect() {
    if let Some((_, token)) = current().as_ref() {
        token.cancel();
    }
}

async fn work(app: &AppHandle, download: Download) {
    let token = CancellationToken::new();
    *current() = Some((download.id, token.clone()));
    let result = run(app, &download, &token).await;
    *current() = None;
    if !saved::is_waiting(download.id).unwrap_or(true) {
        saved::remove_part(&download.path);
        _ = app.emit(CHANGED_EVENT, ());
        return;
    }
    let result = match result {
        Ok(Outcome::Stopped) => return,
        Ok(Outcome::Done) => finish(&download),
        Err(e) => Err(e),
    };
    let problem = result.as_ref().err().map(describe);
    if let Some(problem) = &problem {
        log(format!("A download failed: {problem}"));
        if let Err(e) = saved::set_problem(download.id, Some(problem)) {
            log(format!("Failed to save that a download failed: {e:?}"));
            tokio::time::sleep(MAX_RETRY_WAIT).await;
        }
    }
    let finished = Finished {
        title: download.title,
        path: result.unwrap_or_default(),
        problem,
        left: saved::count_waiting().unwrap_or_default(),
    };
    _ = app.emit(CHANGED_EVENT, ());
    _ = app.emit(FINISHED_EVENT, finished);
}

/// Gives the file its own name. Returns where it is.
fn finish(download: &Download) -> Result<String> {
    let path = if download.path.exists() {
        saved::get_free_path(download.path.clone())?
    } else {
        download.path.clone()
    };
    std::fs::rename(saved::get_part_path(&download.path), &path)?;
    saved::finish_download(download.id, &path)?;
    Ok(path.to_string_lossy().to_string())
}

/// In plain words. Never with the address, as that contains the login.
fn describe(error: &anyhow::Error) -> String {
    if let Some(e) = error.downcast_ref::<std::io::Error>() {
        return if e.raw_os_error() == Some(DISK_FULL) {
            NO_ROOM.to_string()
        } else {
            format!("The file can't be saved: {e}")
        };
    }
    if error.downcast_ref::<reqwest::Error>().is_some() {
        return "The connection to your provider keeps failing".to_string();
    }
    error.to_string()
}

async fn run(app: &AppHandle, download: &Download, token: &CancellationToken) -> Result<Outcome> {
    let channel = &download.job.channel;
    let source_id = channel.source_id.context("This one has no playlist")?;
    let key = format!("{DOWNLOAD_KEY}{}", download.id);
    loop {
        let source = sql::get_source_from_id(source_id)
            .map_err(|_| anyhow!("The playlist this comes from was removed"))?;
        if reserve(app, &source, &key, token).await {
            let result = keep_fetching(app, download, &source, token).await;
            let state = app.state::<Mutex<AppState>>();
            _ = utils::remove_from_play_stop(state, &source_id, &key).await;
            return result;
        }
        report(app, download, 0, None, 0.0, true);
        tokio::select! {
            _ = token.cancelled() => return Ok(Outcome::Stopped),
            _ = tokio::time::sleep(CHECK_ROOM_EVERY) => {}
        }
    }
}

/// Takes a stream, if there is one to spare.
pub async fn reserve(app: &AppHandle, source: &Source, key: &str, token: &CancellationToken) -> bool {
    if !crate::vpn::is_ready() {
        return false;
    }
    let state = app.state::<Mutex<AppState>>();
    let mut state = state.lock().await;
    let streams = state.play_stop.entry(source.id.unwrap_or_default()).or_default();
    if streams.len() >= utils::get_max_with_downloads(source) {
        return false;
    }
    streams.insert(key.to_string(), token.clone());
    true
}

/// Carries on where it was after every failure, until that no longer gets it anywhere.
async fn keep_fetching(
    app: &AppHandle,
    download: &Download,
    source: &Source,
    token: &CancellationToken,
) -> Result<Outcome> {
    let client = get_client(download.job.headers.as_ref(), source)?;
    let part = saved::get_part_path(&download.path);
    if let Some(folder) = part.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    let mut failures = 0;
    loop {
        let before = get_size(&part).await;
        let error = match fetch(app, &client, download, &part, token).await {
            Ok(outcome) => return Ok(outcome),
            Err(e) => e,
        };
        if error.is::<Refused>() || error.is::<std::io::Error>() {
            return Err(error);
        }
        failures = if get_size(&part).await > before + PROGRESS_BYTES { 1 } else { failures + 1 };
        if failures >= MAX_FAILURES {
            return Err(error);
        }
        tokio::select! {
            _ = token.cancelled() => return Ok(Outcome::Stopped),
            _ = tokio::time::sleep((RETRY_EVERY * failures).min(MAX_RETRY_WAIT)) => {}
        }
    }
}

async fn get_size(file: &Path) -> u64 {
    tokio::fs::metadata(file).await.map_or(0, |x| x.len())
}

pub(crate) fn get_client(own: Option<&ChannelHttpHeaders>, source: &Source) -> Result<Client> {
    let mut headers = HeaderMap::new();
    if let Some(origin) = own.and_then(|x| x.http_origin.as_ref()) {
        headers.insert("Origin", HeaderValue::from_str(origin)?);
    }
    if let Some(referrer) = own.and_then(|x| x.referrer.as_ref()) {
        headers.insert("Referer", HeaderValue::from_str(referrer)?);
    }
    let user_agent = own
        .and_then(|x| x.user_agent.clone())
        .or(source.stream_user_agent.clone())
        .unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());
    Ok(crate::vpn::client()?
        .danger_accept_invalid_certs(true)
        // Otherwise it isn't known how much is still to come.
        .no_gzip()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .user_agent(user_agent)
        .default_headers(headers)
        .build()?)
}

/// Adds the rest to what there is already.
async fn fetch(
    app: &AppHandle,
    client: &Client,
    download: &Download,
    part: &Path,
    token: &CancellationToken,
) -> Result<Outcome> {
    let mut received = get_size(part).await;
    let url = download.job.channel.url.as_ref().context("This one has no address")?;
    let mut request = client.get(url);
    if received > 0 {
        request = request.header(RANGE, format!("bytes={received}-"));
    }
    let response = tokio::select! {
        _ = token.cancelled() => return Ok(Outcome::Stopped),
        response = request.send() => response.map_err(|e| e.without_url())?,
    };
    let status = response.status();
    let total = match status {
        StatusCode::PARTIAL_CONTENT => {
            let (start, total) = get_range(&response).context("The provider's answer makes no sense")?;
            if start != received {
                tokio::fs::remove_file(part).await?;
                bail!("The provider sent another part than asked for");
            }
            total
        }
        StatusCode::RANGE_NOT_SATISFIABLE => {
            // It was all there already, or it's another file now.
            let total = response
                .headers()
                .get("content-range")
                .and_then(|x| x.to_str().ok()?.rsplit('/').next()?.parse::<u64>().ok());
            if total == Some(received) {
                return Ok(Outcome::Done);
            }
            tokio::fs::remove_file(part).await?;
            bail!("The provider can't continue this download");
        }
        StatusCode::NOT_FOUND | StatusCode::GONE => {
            return Err(Refused("Your provider doesn't have this one anymore".into()).into());
        }
        status if !status.is_success() => bail!("Your provider refused it (error {})", status.as_u16()),
        _ => {
            received = 0;
            response.content_length()
        }
    };
    let is_page = |x: &HeaderValue| x.to_str().is_ok_and(|x| x.starts_with("text/"));
    if response.headers().get(CONTENT_TYPE).is_some_and(is_page) {
        bail!("Your provider sent a message instead of the video");
    }

    let needed = total.unwrap_or(received).saturating_sub(received) + KEEP_FREE_BYTES;
    let folder = part.parent().unwrap_or(part).to_string_lossy();
    if crate::settings::get_free_space(&folder).is_some_and(|free| free < needed) {
        return Err(Refused(NO_ROOM.into()).into());
    }

    let mut options = tokio::fs::OpenOptions::new();
    let file = if received > 0 {
        options.append(true).open(part).await?
    } else {
        options.write(true).create(true).truncate(true).open(part).await?
    };
    let mut file = BufWriter::with_capacity(BUFFER_BYTES, file);
    let result = receive(app, download, response, &mut file, &mut received, total, token).await;
    // Also after a failure, as it carries on from here.
    file.flush().await?;
    file.get_ref().sync_all().await?;
    let outcome = result?;
    if matches!(outcome, Outcome::Done) && (received == 0 || total.is_some_and(|x| received < x)) {
        bail!("The provider stopped halfway");
    }
    Ok(outcome)
}

async fn receive(
    app: &AppHandle,
    download: &Download,
    mut response: reqwest::Response,
    file: &mut BufWriter<tokio::fs::File>,
    received: &mut u64,
    total: Option<u64>,
    token: &CancellationToken,
) -> Result<Outcome> {
    let mut reported = Instant::now();
    let mut reported_bytes = *received;
    let mut speed: Option<f64> = None;
    report(app, download, *received, total, 0.0, false);
    loop {
        let chunk = tokio::select! {
            biased;
            _ = token.cancelled() => return Ok(Outcome::Stopped),
            chunk = response.chunk() => chunk.map_err(|e| e.without_url())?,
        };
        let Some(chunk) = chunk else {
            return Ok(Outcome::Done);
        };
        file.write_all(&chunk).await?;
        *received += chunk.len() as u64;
        let elapsed = reported.elapsed();
        if elapsed >= REPORT_EVERY {
            let now = (*received - reported_bytes) as f64 / elapsed.as_secs_f64();
            let smooth = speed.map_or(now, |before| before * 0.8 + now * 0.2);
            speed = Some(smooth);
            report(app, download, *received, total, smooth, false);
            reported = Instant::now();
            reported_bytes = *received;
        }
    }
}

#[derive(Serialize)]
pub struct FileSize {
    /// Nothing when the provider doesn't say.
    bytes: Option<u64>,
    /// There is no stream to spare to ask it with.
    busy: bool,
}

/// How large a download will be. Asks one at a time, as the provider may count it as a stream.
pub async fn get_file_size(app: &AppHandle, channel: Channel) -> Result<FileSize> {
    /// Used again for the same playlist, as connecting takes longer than the answer.
    static CLIENT: Mutex<Option<(i64, Option<String>, Client)>> = Mutex::const_new(None);
    let mut known = CLIENT.lock().await;
    let source_id = channel.source_id.context("This one has no playlist")?;
    let source = sql::get_source_from_id(source_id)?;
    let headers = match channel.id {
        Some(id) => sql::get_channel_headers_by_id(id)?,
        None => None,
    };
    let agent = source.stream_user_agent.clone();
    let client = match known.as_ref() {
        Some((id, used, client)) if headers.is_none() && *id == source_id && *used == agent => client.clone(),
        _ => {
            let client = get_client(headers.as_ref(), &source)?;
            if headers.is_none() {
                *known = Some((source_id, agent, client.clone()));
            }
            client
        }
    };
    let url = channel.url.context("This one has no address")?;

    let key = format!("{DOWNLOAD_KEY}size");
    let token = CancellationToken::new();
    if !reserve(app, &source, &key, &token).await {
        return Ok(FileSize { bytes: None, busy: true });
    }
    let result = tokio::select! {
        _ = token.cancelled() => Ok(FileSize { bytes: None, busy: true }),
        bytes = ask_size(&client, &url) => bytes.map(|bytes| FileSize { bytes, busy: false }),
    };
    let state = app.state::<Mutex<AppState>>();
    _ = utils::remove_from_play_stop(state, &source_id, &key).await;
    result
}

async fn ask_size(client: &Client, url: &str) -> Result<Option<u64>> {
    let is_video = |x: &reqwest::Response| {
        let kind = x.headers().get(CONTENT_TYPE).and_then(|x| x.to_str().ok());
        x.status().is_success() && !kind.is_some_and(|x| x.starts_with("text/"))
    };
    let answer = client.head(url).timeout(SIZE_TIMEOUT).send().await;
    if let Ok(answer) = answer.as_ref()
        && is_video(answer)
    {
        // Its own content_length() is about the answer, which is empty.
        let length = answer.headers().get(CONTENT_LENGTH);
        let bytes = length.and_then(|x| x.to_str().ok()?.parse().ok()).filter(|x| *x > 0);
        if bytes.is_some() {
            return Ok(bytes);
        }
    }
    // Not every provider answers that. This asks for the first byte only.
    let request = client.get(url).header(RANGE, "bytes=0-0").timeout(SIZE_TIMEOUT);
    let answer = request.send().await.map_err(|e| e.without_url())?;
    if !is_video(&answer) {
        return Ok(None);
    }
    Ok(match answer.status() {
        StatusCode::PARTIAL_CONTENT => get_range(&answer).and_then(|(_, total)| total),
        _ => answer.content_length(),
    })
}

/// Where the answer starts, and how large the whole file is.
pub fn get_range(response: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    parse_range(response.headers().get("content-range")?.to_str().ok()?)
}

fn parse_range(range: &str) -> Option<(u64, Option<u64>)> {
    let (part, total) = range.strip_prefix("bytes ")?.split_once('/')?;
    Some((part.split('-').next()?.parse().ok()?, total.parse().ok()))
}

fn report(app: &AppHandle, download: &Download, received: u64, total: Option<u64>, speed: f64, paused: bool) {
    let progress = Progress { id: download.id, received, total, speed, paused };
    _ = app.emit(PROGRESS_EVENT, progress);
}

#[cfg(test)]
mod test_downloads {
    use super::parse_range;

    #[test]
    fn reads_which_part_was_sent() {
        assert_eq!(parse_range("bytes 500-999/1000"), Some((500, Some(1000))));
        assert_eq!(parse_range("bytes 500-999/*"), Some((500, None)));
        assert_eq!(parse_range("nonsense"), None);
    }
}
