use crate::types::{AppState, ChannelPreserve};
use crate::{
    backup,
    log::log,
    media_type,
    sql,
    types::Source,
};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Local, Utc};
use indexmap::IndexMap;
use regex::Regex;
use reqwest::Client;
use serde::Serialize;
use std::{
    collections::HashMap,
    env::consts::OS,
    fs::File,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
#[cfg(any(windows, target_os = "macos"))]
use std::env::current_exe;
use tauri::State;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use which::which;

const MACOS_POTENTIAL_PATHS: [&str; 3] = [
    "/opt/local/bin",    // MacPorts
    "/opt/homebrew/bin", // Homebrew on AARCH64 Mac
    "/usr/local/bin",    // Homebrew on AMD64 Mac
];

/// Matches `defaultUserAgent` in source-tile.component.ts
pub const DEFAULT_USER_AGENT: &str = "MangoIPTV";
/// Starts the names of downloads among the streams that are open.
pub const DOWNLOAD_KEY: &str = "download-";
/// The same for scheduled recordings, which nothing else may stop.
pub const RECORDING_KEY: &str = "recording-";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(90);
const REFRESH_CANCELLED: &str = "The refresh was cancelled. Please remove and re-add the source(s) if the drop in channels is expected.";

static ILLEGAL_CHARS_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[<>:"/\\|?*\x00-\x1F]"#).unwrap());
static XTREAM_LIVE_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(/live)?/[^/]+/[^/]+/\d+$").unwrap());

#[cfg(target_os = "linux")]
pub const NVIDIA_FIX_WAYLAND_ENV_VAR: &str = "__NV_DISABLE_EXPLICIT_SYNC";
#[cfg(target_os = "linux")]
pub const NVIDIA_FIX_X11_ENV_VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
#[cfg(target_os = "linux")]
pub const WAYLAND_ENV_VAR: &str = "WAYLAND_DISPLAY";

pub fn check_missing_sections(
    before: &HashMap<u8, usize>,
    after: &HashMap<u8, usize>,
) -> Result<()> {
    for (media_type, name) in media_type::SECTIONS {
        if before.contains_key(&media_type) && !after.contains_key(&media_type) {
            bail!("The provider did not return any {name}. {REFRESH_CANCELLED}");
        }
    }
    Ok(())
}

pub fn check_channel_drop(before: &HashMap<u8, usize>, after: &HashMap<u8, usize>) -> Result<()> {
    let before: usize = before.values().sum();
    let after: usize = after.values().sum();
    if after * 4 < before {
        bail!("The provider only returned {after} channels out of {before}. {REFRESH_CANCELLED}");
    }
    Ok(())
}

pub fn get_local_time(timestamp: i64) -> Result<DateTime<Local>> {
    let datetime = DateTime::<Utc>::from_timestamp(timestamp, 0).context("no time")?;
    Ok(DateTime::<Local>::from(datetime))
}

pub async fn remove_from_play_stop(
    state: State<'_, Mutex<AppState>>,
    source_id: &i64,
    key: &str,
) -> Result<Option<CancellationToken>> {
    let mut state = state.lock().await;
    let map = state
        .play_stop
        .get_mut(&source_id)
        .context("no indexMap for sourceId")?;
    Ok(map.shift_remove(key))
}

/// How many streams may be open when some are downloads. Without a limit of its own, a source
/// gets one to watch and one to download with.
pub fn get_max_with_downloads(source: &Source) -> usize {
    source.max_streams.unwrap_or(2).into()
}

/// Call when something starts playing, as watching goes before downloading.
pub async fn pause_downloads(source: &Source, state: &State<'_, Mutex<AppState>>) {
    let mut guard = state.lock().await;
    let Some(streams) = source.id.and_then(|id| guard.play_stop.get_mut(&id)) else {
        return;
    };
    if streams.len() <= get_max_with_downloads(source) {
        return;
    }
    streams.retain(|key, token| {
        let download = key.starts_with(DOWNLOAD_KEY);
        if download {
            token.cancel();
        }
        !download
    });
}

fn is_watched(key: &str) -> bool {
    !key.starts_with(DOWNLOAD_KEY) && !key.starts_with(RECORDING_KEY)
}

/// Fails when scheduled recordings leave no stream to watch with. `alongside` is for a second one in Multiview.
pub async fn check_room(source: &Source, alongside: bool, state: &State<'_, Mutex<AppState>>) -> Result<()> {
    let guard = state.lock().await;
    let Some(streams) = source.id.and_then(|id| guard.play_stop.get(&id)) else {
        return Ok(());
    };
    let recordings = streams.keys().filter(|key| key.starts_with(RECORDING_KEY)).count();
    let needed = if alongside { streams.keys().filter(|key| is_watched(key)).count() + 1 } else { 1 };
    let max = get_max_with_downloads(source);
    if recordings > 0 && recordings + needed > max {
        bail!(
            "A programme is being recorded, and your provider allows {max} stream{} at a time. You can stop the \
            recording on the Recordings page",
            if max == 1 { "" } else { "s" }
        );
    }
    Ok(())
}

pub async fn is_watching(source: &Source, state: &State<'_, Mutex<AppState>>) -> bool {
    let guard = state.lock().await;
    source.id.and_then(|id| guard.play_stop.get(&id)).is_some_and(|x| x.keys().any(|key| is_watched(key)))
}

/// Takes a stream for a scheduled recording. Downloads make room, and what is playing only if `close` says so.
pub async fn reserve_recording(
    source: &Source,
    key: &str,
    token: &CancellationToken,
    close: bool,
    state: &State<'_, Mutex<AppState>>,
) -> bool {
    let mut guard = state.lock().await;
    let streams = guard.play_stop.entry(source.id.unwrap_or_default()).or_default();
    let max = get_max_with_downloads(source);
    while streams.len() >= max {
        let download = streams.keys().position(|x| x.starts_with(DOWNLOAD_KEY));
        let watched = streams.keys().position(|x| is_watched(x)).filter(|_| close);
        let Some((_, other)) = download.or(watched).and_then(|index| streams.shift_remove_index(index)) else {
            return false;
        };
        other.cancel();
    }
    streams.insert(key.to_string(), token.clone());
    true
}

pub async fn handle_max_streams(source: &Source, state: &State<'_, Mutex<AppState>>) -> Result<()> {
    let mut guard = state.lock().await;
    let channels = guard
        .play_stop
        .get_mut(source.id.as_ref().context("no id")?);
    if channels.is_none() {
        return Ok(());
    }
    let channels = channels.context("no channels")?;
    let watching: Vec<usize> = channels
        .keys()
        .enumerate()
        .filter(|(_, key)| is_watched(key))
        .map(|(index, _)| index)
        .collect();
    let recordings = channels.keys().filter(|key| key.starts_with(RECORDING_KEY)).count();
    let left = get_max_with_downloads(source).saturating_sub(recordings);
    if watching.len() < usize::from(source.max_streams.unwrap_or(1)).min(left) {
        return Ok(());
    }
    let oldest = watching.first().context("no streams allowed")?;
    let (_, token) = channels
        .shift_remove_index(*oldest)
        .context("failed to remove channel from indexMap")?;
    token.cancel();
    Ok(())
}

pub async fn insert_play_token(
    source_id: i64,
    key: String,
    token: CancellationToken,
    state: &State<'_, Mutex<AppState>>,
) -> Result<()> {
    let mut guard = state.lock().await;
    if guard.play_stop.get(&source_id).is_none() {
        guard
            .play_stop
            .insert(source_id, IndexMap::<String, CancellationToken>::new());
    }
    let map = guard
        .play_stop
        .get_mut(&source_id)
        .context("no indexMap found")?;
    map.insert(key, token);
    Ok(())
}

/// How much memory this PC has, in bytes.
pub fn get_memory() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: made of plain numbers. Windows checks the size, and fills in the rest.
        let mut memory: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut memory) } != 0 {
            return memory.ullTotalPhys;
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(memory) = crate::mac_system::get_memory() {
        return memory;
    }
    8 << 30
}

pub fn get_extension(url: String) -> String {
    let path = url.split('?').next().unwrap_or_default();
    path.rsplit('.')
        .next()
        .filter(|ext| !ext.contains('/') && *ext != "php")
        .unwrap_or("mp4")
        .to_string()
}

pub fn sanitize(str: String) -> String {
    ILLEGAL_CHARS_REGEX.replace_all(&str, "").to_string()
}

pub fn get_bin(bin: &str) -> String {
    // The ones the installer brought along were tried with this version, others on the PC weren't.
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(path) = get_bundled_folder()
        .map(|folder| folder.join(format!("{bin}{}", std::env::consts::EXE_SUFFIX)))
        .filter(|path| path.is_file())
    {
        return path.to_string_lossy().to_string();
    }
    if OS == "macos" && which(bin).is_err() {
        return find_macos_bin(bin);
    }
    bin.to_string()
}

/// Where the installer puts mpv, ffmpeg and yt-dlp.
#[cfg(windows)]
fn get_bundled_folder() -> Option<PathBuf> {
    Some(current_exe().ok()?.parent()?.join("deps"))
}

/// On a Mac they're next to the app's own program, in "Contents/MacOS".
#[cfg(target_os = "macos")]
fn get_bundled_folder() -> Option<PathBuf> {
    Some(current_exe().ok()?.parent()?.to_path_buf())
}

/// mpv looks for yt-dlp by itself. Only call this before anything else has started.
pub fn use_bundled_programs() {
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(folder) = get_bundled_folder()
        .filter(|folder| folder.join(format!("yt-dlp{}", std::env::consts::EXE_SUFFIX)).is_file())
    {
        let others = std::env::var_os("PATH").unwrap_or_default();
        let all = std::iter::once(folder).chain(std::env::split_paths(&others));
        if let Ok(path) = std::env::join_paths(all) {
            // SAFETY: there are no other threads yet.
            unsafe { std::env::set_var("PATH", path) };
        }
    }
}

pub fn find_macos_bin(bin: &str) -> String {
    return MACOS_POTENTIAL_PATHS
        .iter()
        .map(|path| {
            let mut path = Path::new(path).to_path_buf();
            path.push(bin);
            return path;
        })
        .find(|path| path.exists())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| {
            log(format!("Could not find {} on MacOS host", bin));
            return bin.to_string();
        });
}

pub fn serialize_to_file<T: Serialize>(obj: T, path: String) -> Result<()> {
    let data = serde_json::to_string(&obj)?;
    std::fs::write(path, data)?;
    Ok(())
}

pub fn backup_favs(source_id: i64, path: String) -> Result<()> {
    sql::do_tx(|tx| {
        let preserve = sql::get_preserve(tx, source_id, true)?;
        serialize_to_file(preserve, path)?;
        Ok(())
    })?;
    Ok(())
}

pub fn restore_favs(source_id: i64, path: String) -> Result<()> {
    let data = std::fs::read_to_string(path)?;
    let preserve: Vec<ChannelPreserve> = serde_json::from_str(&data)?;
    sql::do_tx(|tx| {
        sql::restore_preserve(tx, source_id, preserve)?;
        Ok(())
    })?;
    Ok(())
}

pub fn is_container() -> bool {
    std::env::var("container").is_ok()
}

pub fn is_ts_stream(url: &str, source_url: Option<&str>) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let path = url.path().to_lowercase();
    let query = url.query().unwrap_or_default().to_lowercase();
    let source_url = source_url.unwrap_or_default();
    if path.ends_with(".m3u8")
        || query.contains("m3u8")
        || query.contains("output=hls")
        || query.contains("output_format=hls")
        || source_url.contains("output=m3u8")
        || source_url.contains("output=hls")
    {
        return false;
    }
    path.ends_with(".ts")
        || XTREAM_LIVE_REGEX.is_match(&path)
        || source_url.contains("output=ts")
        || source_url.contains("output=mpegts")
}

pub fn create_nuke_request() -> Result<()> {
    let path = get_nuke_path()?;
    std::fs::create_dir_all(path.parent().context("no parent dir")?)?;
    File::create(path)?;
    Ok(())
}

fn get_nuke_path() -> Result<PathBuf> {
    let path = crate::app_dirs::project_dirs()?;
    let path = path.cache_dir();
    let path = path.join("nuke.txt");
    Ok(path)
}

pub fn check_nuke() -> Result<()> {
    let path = get_nuke_path()?;
    if !path.exists() {
        return Ok(());
    }
    backup::delete_data()?;
    // Last, so it's tried again the next time if something couldn't be removed.
    Ok(std::fs::remove_file(path)?)
}

/// For the provider's lists. Gives up when nothing comes in any more, instead of waiting forever.
pub fn get_client(user_agent: &str) -> Result<Client> {
    Ok(crate::vpn::client()?
        .user_agent(user_agent)
        .danger_accept_invalid_certs(true)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()?)
}

pub fn get_user_agent_from_source(source: &Source) -> Result<String> {
    let user_agent: &str = source
        .user_agent
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);
    Ok(user_agent.to_string())
}

#[cfg(test)]
mod test_utils {
    use std::collections::HashMap;

    use super::{
        check_channel_drop, check_missing_sections, get_extension, is_ts_stream, sanitize,
    };
    use crate::media_type::{LIVESTREAM, MOVIE};

    #[test]
    fn test_partial_refresh() {
        let full = HashMap::from([(LIVESTREAM, 50), (MOVIE, 50)]);
        let live_only = HashMap::from([(LIVESTREAM, 50)]);
        let tiny = HashMap::from([(LIVESTREAM, 12), (MOVIE, 12)]);
        assert!(check_missing_sections(&live_only, &full).is_ok());
        assert!(check_missing_sections(&full, &live_only).is_err());
        assert!(check_channel_drop(&full, &live_only).is_ok());
        assert!(check_channel_drop(&full, &tiny).is_err());
    }

    #[test]
    fn test_get_extension() {
        for (url, expected) in [
            ("http://a.b/movie/u/p/1.mkv", "mkv"),
            ("http://a.b/1.mkv?token=a.b", "mkv"),
            ("http://a.b/movie/u/p/1", "mp4"),
            ("http://a.b/movie.php?id=1", "mp4"),
        ] {
            assert_eq!(get_extension(url.to_string()), expected);
        }
    }

    #[test]
    fn test_is_ts_stream() {
        let ts = Some("http://a.b/get.php?username=u&password=p&output=ts");
        let hls = Some("http://a.b/get.php?username=u&password=p&output=m3u8");
        assert!(is_ts_stream("http://a.b/live/u/p/1.ts", None));
        assert!(is_ts_stream("http://a.b:80/u/p/1", None));
        assert!(is_ts_stream("http://a.b/live/u/p/1", None));
        assert!(is_ts_stream("http://a.b/play/token", ts));
        assert!(is_ts_stream("http://a.b/play/1.mp4?a=b", ts));
        assert!(!is_ts_stream("http://a.b/play/token", hls));
        assert!(!is_ts_stream("http://a.b/live/u/p/1", hls));
        assert!(!is_ts_stream("http://a.b/play/token", None));
        assert!(!is_ts_stream("http://a.b/u/p/1.m3u8", ts));
        assert!(!is_ts_stream("http://a.b/u/p/1?output_format=hls", None));
        assert!(!is_ts_stream("http://a.b/u/p/1?output=hls", None));
        assert!(is_ts_stream("http://a.b/u/p/1?token=hls1", None));
        assert!(!is_ts_stream("http://a.b/u/p/1?output_format=m3u8", ts));
    }

    #[test]
    fn test_sanitize() {
        assert_eq!(
            "SuperShow Who will win the million".to_string(),
            sanitize("SuperShow: Who will win the million?".to_string())
        );
    }
}
