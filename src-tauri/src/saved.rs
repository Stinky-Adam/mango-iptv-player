//! The recordings and downloads the app knows of. The files themselves can be anywhere.

use crate::{
    cast::{self, Credit},
    embedded, media_type, scheduled,
    settings::{get_download_folder, get_recording_folder, get_settings},
    sql,
    titles::parse_title,
    types::{Channel, ChannelHttpHeaders},
    utils::{get_extension, sanitize},
};
use anyhow::{Context, Result, bail};
use regex::Regex;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, UNIX_EPOCH},
};

/// Unfinished downloads have this after their name, so they never look like a finished one.
pub const PART: &str = ".part";
const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "mkv", "avi", "ts", "mov", "m4v"];
const MAX_NAME_LENGTH: usize = 120;
/// A refresh can keep the database to itself for a while.
const DATABASE_TIMEOUT: Duration = Duration::from_secs(120);

/// What it takes to download something, also after the playlist was refreshed or the app closed.
#[derive(Serialize, Deserialize)]
pub struct Job {
    pub channel: Channel,
    pub headers: Option<ChannelHttpHeaders>,
}

pub struct Download {
    pub id: i64,
    pub title: String,
    pub path: PathBuf,
    pub job: Job,
}

#[derive(Serialize)]
pub struct SavedFile {
    id: i64,
    recording: bool,
    path: String,
    /// Says which film or episode it is, see `get_key`.
    key: Option<String>,
    title: String,
    /// The title was typed by the user, or taken from one that was shown.
    named: bool,
    show: Option<String>,
    season: Option<i64>,
    episode: Option<i64>,
    image: Option<String>,
    created: i64,
    /// Not finished yet, or failed when there is a problem too.
    waiting: bool,
    problem: Option<String>,
    /// Of an unfinished download, what there is of it.
    size: u64,
    /// Moved, deleted, or on a drive that isn't there.
    missing: bool,
    recording_now: bool,
}

#[derive(Deserialize)]
pub struct NewDownload {
    channel: Channel,
    key: Option<String>,
    title: Option<String>,
    /// Chosen by the user. Otherwise it goes in the downloads folder.
    path: Option<String>,
}

#[derive(Serialize)]
pub struct Added {
    added: usize,
    /// Were downloaded before, or are waiting already.
    already: usize,
}

struct Show {
    name: String,
    season: i64,
    image: Option<String>,
}

/// Runs something on the database, waiting until a refresh is done with it.
pub(crate) fn write<T>(work: impl Fn(&rusqlite::Connection) -> rusqlite::Result<T>) -> Result<T> {
    let started = Instant::now();
    loop {
        match work(&*sql::get_conn()?) {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy
                    && started.elapsed() < DATABASE_TIMEOUT =>
            {
                std::thread::sleep(Duration::from_millis(500))
            }
            result => return Ok(result?),
        }
    }
}

/// Stays the same when the playlist is refreshed, and has no login in it.
/// Matches `getKey` in saved.service.ts
fn get_key(channel: &Channel) -> String {
    let url = channel.url.as_deref().unwrap_or_default();
    let file = url.split('?').next().and_then(|x| x.rsplit('/').next());
    format!(
        "{}|{}|{}",
        channel.source_id.unwrap_or_default(),
        file.unwrap_or_default(),
        channel.name
    )
}

pub fn get_part_path(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}{PART}", path.to_string_lossy()))
}

pub fn list() -> Result<Vec<SavedFile>> {
    let mut files = sql::get_conn()?
        .prepare("SELECT * FROM saved_files ORDER BY id DESC")?
        .query_map([], row_to_file)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for file in &mut files {
        let path = Path::new(&file.path);
        let found = if file.waiting { fs::metadata(get_part_path(path)) } else { fs::metadata(path) };
        file.missing = !file.waiting && found.is_err();
        file.size = found.map_or(0, |x| x.len());
        file.recording_now = file.recording && is_recording_to(path);
    }
    Ok(files)
}

/// The same recording is in another file now.
#[cfg(target_os = "macos")]
pub fn move_recording(from: &Path, to: &Path) -> Result<()> {
    let paths = [to, from].map(|x| x.to_string_lossy());
    write(|conn| conn.execute("UPDATE saved_files SET path = ? WHERE recording = 1 AND path = ?", params![paths[0], paths[1]]))?;
    Ok(())
}

/// The recordings that are there and complete.
#[cfg(target_os = "macos")]
pub fn get_finished_recordings() -> Result<Vec<PathBuf>> {
    let files = list()?.into_iter().filter(|x| x.recording && !x.recording_now && !x.missing);
    Ok(files.map(|x| x.path.into()).collect())
}

fn row_to_file(row: &Row) -> rusqlite::Result<SavedFile> {
    Ok(SavedFile {
        id: row.get("id")?,
        recording: row.get("recording")?,
        path: row.get("path")?,
        key: row.get("key")?,
        title: row.get("title")?,
        named: row.get::<_, Option<bool>>("named")?.unwrap_or(false),
        show: row.get("show")?,
        season: row.get("season")?,
        episode: row.get("episode")?,
        image: row.get("image")?,
        created: row.get("created")?,
        waiting: row.get::<_, Option<String>>("job")?.is_some(),
        problem: row.get("problem")?,
        size: 0,
        missing: false,
        recording_now: false,
    })
}

// Recordings

pub fn add_recording(path: &Path, title: &str, named: bool, image: Option<&str>) -> Result<()> {
    write(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO saved_files (recording, path, title, named, image, created)
             VALUES (1, ?, ?, ?, ?, unixepoch())",
            params![path.to_string_lossy(), title, named, image],
        )
    })?;
    Ok(())
}

/// When there turned out to be nothing in it.
pub fn forget_recording(path: &Path) -> Result<()> {
    write(|conn| conn.execute("DELETE FROM saved_files WHERE recording = 1 AND path = ?", [path.to_string_lossy()]))?;
    Ok(())
}

fn is_recording_to(path: &Path) -> bool {
    embedded::is_recording_to(path) || scheduled::is_recording_to(path)
}

pub struct SavedRecording {
    id: i64,
    pub path: PathBuf,
    pub image: Option<String>,
}

/// One that is finished.
pub fn get_recording(id: i64) -> Result<SavedRecording> {
    let recording = sql::get_conn()?.query_row(
        "SELECT id, path, image FROM saved_files WHERE id = ? AND recording = 1",
        [id],
        |row| {
            Ok(SavedRecording {
                id: row.get(0)?,
                path: PathBuf::from(row.get::<_, String>(1)?),
                image: row.get(2)?,
            })
        },
    )?;
    if is_recording_to(&recording.path) {
        bail!("This is still being recorded");
    }
    Ok(recording)
}

/// Puts another file in its place. The original goes to the Recycle Bin.
pub fn replace_recording(recording: &SavedRecording, new: PathBuf) -> Result<PathBuf> {
    if let Err(e) = recycle(&recording.path) {
        _ = fs::remove_file(new);
        return Err(e);
    }
    // It's shorter now.
    crate::progress::forget_file(recording.id)?;
    if fs::rename(&new, &recording.path).is_ok() {
        return Ok(recording.path.clone());
    }
    // Then it keeps its own name.
    write(|conn| {
        conn.execute(
            "UPDATE saved_files SET path = ? WHERE id = ?",
            params![new.to_string_lossy(), recording.id],
        )
    })?;
    Ok(new)
}

/// Gives the file that name too. Returns where it is now.
pub fn rename_recording(id: i64, title: &str) -> Result<PathBuf> {
    let title: String = title.trim().chars().take(MAX_NAME_LENGTH).collect();
    if title.is_empty() {
        bail!("Type a name first");
    }
    let old = get_recording(id)?.path;
    let extension = old.extension().unwrap_or_default().to_string_lossy().to_string();
    let wanted = old.with_file_name(format!("{}.{extension}", clean(&title)));
    // Windows sees no difference between capitals and small letters.
    let same = wanted.to_string_lossy().to_lowercase() == old.to_string_lossy().to_lowercase();
    let new = if same { wanted } else { get_free_path(wanted)? };
    if new != old {
        fs::rename(&old, &new).context("The file can't be renamed. Close it first if it's open somewhere")?;
    }
    let saved = write(|conn| {
        conn.execute(
            "UPDATE saved_files SET title = ?, named = 1, path = ? WHERE id = ?",
            params![title, new.to_string_lossy(), id],
        )
    });
    if let Err(e) = saved {
        _ = fs::rename(&new, &old);
        return Err(e);
    }
    Ok(new)
}

// Downloads

pub fn add_downloads(items: Vec<NewDownload>) -> Result<Added> {
    let folder = PathBuf::from(get_download_folder()?);
    let mut result = Added { added: 0, already: 0 };
    for item in items {
        if add_download(&folder, item)? {
            result.added += 1;
        } else {
            result.already += 1;
        }
    }
    Ok(result)
}

/// False when there is nothing left to do.
fn add_download(folder: &Path, item: NewDownload) -> Result<bool> {
    let channel = item.channel;
    let url = channel.url.clone().context("This one has no address to download from")?;
    let key = item.key.unwrap_or_else(|| get_key(&channel));
    let headers = match channel.id {
        Some(id) => sql::get_channel_headers_by_id(id)?,
        None => None,
    };
    let show = find_show(&channel)?;
    let title = item.title.unwrap_or_else(|| channel.name.clone());
    let episode = channel.episode_num;
    let image = show.as_ref().and_then(|x| x.image.clone()).or(channel.image.clone());
    let job = serde_json::to_string(&Job { channel, headers })?;

    let known: Option<(i64, String, bool, bool)> = sql::get_conn()?
        .query_row(
            "SELECT id, path, job IS NOT NULL, problem IS NOT NULL FROM saved_files
             WHERE recording = 0 AND key = ?",
            [&key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    if let Some((id, path, waiting, failed)) = known {
        if (waiting && !failed) || (!waiting && Path::new(&path).exists()) {
            return Ok(false);
        }
        write(|conn| {
            conn.execute("UPDATE saved_files SET job = ?, problem = NULL WHERE id = ?", params![job, id])
        })?;
        return Ok(true);
    }

    let path = match item.path {
        Some(path) => PathBuf::from(path),
        None => get_free_path(get_target(folder, show.as_ref(), &title, episode, &get_extension(url)))?,
    };
    write(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO saved_files
               (recording, path, key, title, show, season, episode, image, created, job)
             VALUES (0, ?, ?, ?, ?, ?, ?, ?, unixepoch(), ?)",
            params![
                path.to_string_lossy(),
                key,
                title,
                show.as_ref().map(|x| &x.name),
                show.as_ref().map(|x| x.season),
                episode,
                image,
                job
            ],
        )
    })?;
    Ok(true)
}

/// The film or show in the playlists that something was downloaded from. A refresh gives those other ids, so it goes by name.
pub fn find_title(id: i64) -> Result<Option<Channel>> {
    let (key, title, show): (Option<String>, String, Option<String>) = sql::get_conn()?.query_row(
        "SELECT key, title, show FROM saved_files WHERE id = ? AND recording = 0",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let (source_id, listed_name) = key.as_deref().map(read_key).unwrap_or_default();
    let series = show.is_some();
    let name = show.or(listed_name).unwrap_or(title);
    let kind = if series { media_type::SERIE } else { media_type::MOVIE };
    let same = sql::get_conn()?
        .query_row(
            "SELECT * FROM channels
             WHERE name = ? AND media_type = ? AND series_id IS NULL AND url IS NOT NULL
               AND source_id IN (SELECT id FROM sources WHERE enabled = 1)
             ORDER BY source_id = ? DESC, hidden, id LIMIT 1",
            params![name, kind, source_id],
            sql::row_to_channel,
        )
        .optional()?;
    if same.is_some() {
        return Ok(same);
    }
    // The provider may write it differently by now.
    let (title, year) = parse_title(&name);
    let found = cast::pick(&[Credit { title, year, series }], None, &cast::read_names(sql::get_film_names()?));
    let ids: Vec<i64> = found.first().map(|x| x.id).into_iter().collect();
    Ok(cast::get_in_order(&ids)?.into_iter().next())
}

/// The playlist and name out of what `get_key` made.
fn read_key(key: &str) -> (Option<i64>, Option<String>) {
    let mut parts = key.splitn(3, '|');
    let source_id = parts.next().and_then(|x| x.parse().ok());
    (source_id, parts.nth(1).map(str::to_string))
}

/// Which episode of what it is, as many are only called by their title.
#[derive(Serialize)]
pub struct EpisodeOf {
    show: String,
    season: i64,
    episode: Option<i64>,
}

pub fn get_episode_of(channel: &Channel) -> Result<Option<EpisodeOf>> {
    let show = find_show(channel)?;
    Ok(show.map(|x| EpisodeOf { show: x.name, season: x.season, episode: channel.episode_num }))
}

/// The show that an episode belongs to.
fn find_show(channel: &Channel) -> Result<Option<Show>> {
    let Some(series_id) = channel.series_id else {
        return Ok(None);
    };
    let found = sql::get_conn()?
        .query_row(
            "SELECT c.name, c.image, s.season_number FROM channels c
             LEFT JOIN seasons s ON s.id = ?
             WHERE c.media_type = ? AND c.source_id = ? AND c.url = ?",
            params![channel.season_id, media_type::SERIE, channel.source_id, series_id.to_string()],
            |row| {
                Ok(Show {
                    name: row.get(0)?,
                    image: row.get(1)?,
                    season: row.get::<_, Option<i64>>(2)?.unwrap_or(1),
                })
            },
        )
        .optional()?;
    Ok(found)
}

/// Films go in the folder itself, episodes in one for their show and season.
fn get_target(
    folder: &Path,
    show: Option<&Show>,
    title: &str,
    episode: Option<i64>,
    extension: &str,
) -> PathBuf {
    let Some(show) = show else {
        return folder.join(format!("{}.{extension}", clean(title)));
    };
    let season = if show.season == 0 { "Specials".to_string() } else { format!("Season {}", show.season) };
    let code = format!("S{:02} E{:02}", show.season.max(0), episode.unwrap_or_default());
    let name = clean(&format!("{} - {code} - {title}", show.name));
    folder.join(clean(&show.name)).join(season).join(format!("{name}.{extension}"))
}

/// Without what Windows doesn't allow in a name.
pub(crate) fn clean(name: &str) -> String {
    let name: String = sanitize(name.to_string()).chars().take(MAX_NAME_LENGTH).collect();
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() { "Untitled".to_string() } else { name.to_string() }
}

/// Never writes over something that is there already.
pub fn get_free_path(path: PathBuf) -> Result<PathBuf> {
    let conn = sql::get_conn()?;
    let mut statement = conn.prepare("SELECT 1 FROM saved_files WHERE path = ?")?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_string();
    let mut free = path.clone();
    let mut number = 2;
    while free.exists() || statement.exists([free.to_string_lossy()])? {
        free = path.with_file_name(format!("{stem} ({number}).{extension}"));
        number += 1;
    }
    Ok(free)
}

/// The one that has waited longest.
pub fn get_next_download() -> Result<Option<Download>> {
    let found: Option<(i64, String, String, String)> = sql::get_conn()?
        .query_row(
            "SELECT id, title, path, job FROM saved_files
             WHERE job IS NOT NULL AND problem IS NULL ORDER BY id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((id, title, path, job)) = found else {
        return Ok(None);
    };
    Ok(Some(Download { id, title, path: path.into(), job: serde_json::from_str(&job)? }))
}

/// How many are left, without the ones that failed.
pub fn count_waiting() -> Result<i64> {
    Ok(sql::get_conn()?.query_row(
        "SELECT count(*) FROM saved_files WHERE job IS NOT NULL AND problem IS NULL",
        [],
        |row| row.get(0),
    )?)
}

/// False once it has been cancelled.
pub fn is_waiting(id: i64) -> Result<bool> {
    Ok(sql::get_conn()?
        .prepare("SELECT 1 FROM saved_files WHERE id = ? AND job IS NOT NULL")?
        .exists([id])?)
}

/// The address isn't kept, as it contains the login.
pub fn finish_download(id: i64, path: &Path) -> Result<()> {
    write(|conn| {
        conn.execute(
            "UPDATE saved_files SET job = NULL, problem = NULL, path = ?, created = unixepoch() WHERE id = ?",
            params![path.to_string_lossy(), id],
        )
    })?;
    Ok(())
}

pub fn set_problem(id: i64, problem: Option<&str>) -> Result<()> {
    write(|conn| {
        conn.execute("UPDATE saved_files SET problem = ? WHERE id = ?", params![problem, id])
    })?;
    Ok(())
}

/// Takes downloads off the list. The one that is busy cleans up after itself.
pub fn cancel_downloads(ids: &[i64], busy: Option<i64>) -> Result<()> {
    for id in ids {
        let path: Option<String> = sql::get_conn()?
            .query_row(
                "SELECT path FROM saved_files WHERE id = ? AND job IS NOT NULL",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(path) = path else { continue };
        write(|conn| conn.execute("DELETE FROM saved_files WHERE id = ?", [id]))?;
        if busy != Some(*id) {
            remove_part(Path::new(&path));
        }
    }
    Ok(())
}

pub fn remove_part(path: &Path) {
    _ = fs::remove_file(get_part_path(path));
    remove_empty_folders(path);
}

/// The folders of the show and the season that this was in. Ones with something in them stay.
fn remove_empty_folders(path: &Path) {
    let is_season = |x: &&Path| {
        let name = x.file_name().unwrap_or_default().to_string_lossy().to_string();
        name.starts_with("Season ") || name == "Specials"
    };
    if let Some(season) = path.parent().filter(is_season)
        && remove_if_empty(season)
        && let Some(show) = season.parent()
    {
        remove_if_empty(show);
    }
}

fn remove_if_empty(folder: &Path) -> bool {
    // Finder leaves this hidden file in folders that someone looked at.
    #[cfg(target_os = "macos")]
    if fs::read_dir(folder).is_ok_and(|mut x| x.all(|x| x.is_ok_and(|x| x.file_name() == ".DS_Store"))) {
        _ = fs::remove_file(folder.join(".DS_Store"));
    }
    fs::remove_dir(folder).is_ok()
}

// Both

/// Moves the file to the Recycle Bin and takes it off the list.
pub fn delete(id: i64) -> Result<()> {
    let path: String = sql::get_conn()?.query_row(
        "SELECT path FROM saved_files WHERE id = ? AND job IS NULL",
        [id],
        |row| row.get(0),
    )?;
    let path = PathBuf::from(path);
    if is_recording_to(&path) {
        bail!("This is still being recorded");
    }
    if path.exists() {
        recycle(&path)?;
    }
    remove_empty_folders(&path);
    write(|conn| conn.execute("DELETE FROM saved_files WHERE id = ?", [id]))?;
    crate::progress::forget_file(id)
}

#[cfg(target_os = "macos")]
use crate::mac_system::recycle;

#[cfg(not(target_os = "macos"))]
fn recycle(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{
        Shell::{
            FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
            SHFileOperationW,
        },
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    // A list of names, so it ends with two zeros.
    let from: Vec<u16> = std::path::absolute(path)?.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut operation: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    operation.wFunc = FO_DELETE;
    operation.pFrom = from.as_ptr();
    // Windows asks first when the file is too large for the Recycle Bin, and would be gone for good.
    operation.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING) as u16;
    // In front of the app, but never of another program that is in use by now.
    let (window, mut process) = (unsafe { GetForegroundWindow() }, 0);
    unsafe { GetWindowThreadProcessId(window, &mut process) };
    if process == std::process::id() {
        operation.hwnd = window;
    }
    let result = unsafe { SHFileOperationW(&mut operation) };
    if operation.fAnyOperationsAborted != 0 && path.exists() {
        bail!("The file was kept");
    }
    if result != 0 || path.exists() {
        bail!("The file can't be deleted. Close it first if it's open somewhere");
    }
    Ok(())
}

/// Puts what was saved before there was a list on it.
pub fn import() -> Result<()> {
    if get_settings()?.recording_path.is_some() {
        // Someone's own folder can have anything in it.
        return Ok(());
    }
    let recorded = Regex::new(r"^\d{4}(-\d\d){5}( \(part \d+\))?$")?;
    let conn = sql::get_conn()?;
    let mut files = Vec::new();
    for entry in fs::read_dir(get_recording_folder()?)?.flatten() {
        let path = entry.path();
        let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let Ok(details) = entry.metadata() else { continue };
        if !details.is_file() || details.len() == 0 || !VIDEO_EXTENSIONS.contains(&extension.as_str()) {
            continue;
        }
        let created = details.modified()?.duration_since(UNIX_EPOCH)?.as_secs() as i64;
        files.push((created, path));
    }
    files.sort();
    let films: HashSet<String> = files
        .iter()
        .map(|(_, path)| path.file_stem().unwrap_or_default().to_string_lossy().to_string())
        .filter(|name| !recorded.is_match(name))
        .collect();
    for (created, path) in files {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let film = films.contains(&name);
        let channel = conn
            .query_row(
                "SELECT * FROM channels WHERE media_type = ? AND name = ? LIMIT 1",
                params![media_type::MOVIE, name],
                sql::row_to_channel,
            )
            .optional()?;
        conn.execute(
            "INSERT OR IGNORE INTO saved_files (recording, path, key, title, image, created)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![
                !film,
                path.to_string_lossy(),
                channel.as_ref().map(get_key),
                if film { &name } else { "Recording" },
                channel.and_then(|x| x.image),
                created
            ],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod test_saved {
    use super::{Show, clean, get_target, read_key, remove_empty_folders};
    use std::{fs, path::Path};

    #[test]
    fn names_are_allowed_in_windows() {
        assert_eq!(clean("What If...?"), "What If");
        assert_eq!(clean("AC/DC: Live "), "ACDC Live");
        assert_eq!(clean("???"), "Untitled");
        assert_eq!(clean(&"x".repeat(300)).len(), 120);
    }

    #[test]
    fn finds_the_name_in_a_key() {
        assert_eq!(read_key("2|8213.mkv|Heat | Uncut - 1995"), (Some(2), Some("Heat | Uncut - 1995".into())));
        assert_eq!(read_key(""), (None, None));
    }

    #[test]
    fn only_empty_folders_are_removed() {
        let downloads = std::env::temp_dir().join(format!("mango-folders-{}", std::process::id()));
        let (one, two) = (downloads.join("Lost/Season 1"), downloads.join("Lost/Season 2"));
        fs::create_dir_all(&one).unwrap();
        fs::create_dir_all(&two).unwrap();
        fs::write(two.join("b.mp4"), "").unwrap();
        #[cfg(target_os = "macos")]
        for folder in [&one, &two] {
            fs::write(folder.join(".DS_Store"), "").unwrap();
        }
        remove_empty_folders(&one.join("a.mp4"));
        remove_empty_folders(&two.join("a.mp4"));
        assert!(!one.exists() && two.join("b.mp4").exists());
        fs::remove_file(two.join("b.mp4")).unwrap();
        remove_empty_folders(&two.join("b.mp4"));
        // The folder with all downloads stays, also when a movie was the last one in it.
        remove_empty_folders(&downloads.join("Heat.mp4"));
        assert!(!downloads.join("Lost").exists() && downloads.exists());
        fs::remove_dir(downloads).unwrap();
    }

    #[test]
    fn episodes_get_a_folder_per_season() {
        let folder = Path::new("videos");
        let mut show = Show { name: "Knuckles".into(), season: 1, image: None };
        let target = |show: &Show| get_target(folder, Some(show), "The Warrior", Some(3), "mp4");
        assert_eq!(target(&show), folder.join("Knuckles/Season 1/Knuckles - S01 E03 - The Warrior.mp4"));
        show.season = 0;
        assert_eq!(target(&show), folder.join("Knuckles/Specials/Knuckles - S00 E03 - The Warrior.mp4"));
        assert_eq!(get_target(folder, None, "Heat - 1995", None, "mkv"), folder.join("Heat - 1995.mkv"));
    }
}
