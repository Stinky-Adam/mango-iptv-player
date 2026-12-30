use std::{collections::HashMap, env::consts::OS};

use anyhow::{Context, Result};
use directories::UserDirs;
use tauri::AppHandle;

use crate::{explorer, sql, types::Settings};

pub const MPV_PARAMS: &str = "mpvParams";
pub const USE_STREAM_CACHING: &str = "useStreamingCaching";
pub const START_CLOSE_TO_LIVE: &str = "startCloseToLive";
pub const RECORDING_PATH: &str = "recordingPath";
pub const DEFAULT_VIEW: &str = "defaultView";
pub const VOLUME: &str = "volume";
pub const REFRESH_ON_START: &str = "refreshOnStart";
pub const RESTREAM_PORT: &str = "restreamPort";
pub const ENABLE_TRAY_ICON: &str = "enableTrayIcon";
pub const ZOOM: &str = "zoom";
pub const DEFAULT_SORT: &str = "defaultSort";
pub const ENABLE_HWDEC: &str = "enableHWDEC";
pub const ALWAYS_ASK_SAVE: &str = "alwaysAskSave";
pub const ENABLE_GPU: &str = "enableGPU";
pub const EMBEDDED_PLAYER: &str = "embeddedPlayer";
const START_SECTION: &str = "startSection";
const RESUME_CHANNEL: &str = "resumeChannel";
const REFRESH_HOURS: &str = "refreshHours";
const OPEN_FULLSCREEN: &str = "openFullscreen";
const PICTURE_SHAPE: &str = "pictureShape";
const START_VOLUME: &str = "startVolume";
const AUDIO_LANGUAGE: &str = "audioLanguage";
const SUBTITLE_LANGUAGE: &str = "subtitleLanguage";
const FAVORITES_SORT: &str = "favoritesSort";
const DOWNLOAD_PATH: &str = "downloadPath";
const SKIP_BUTTONS: &str = "skipButtons";
const PIP_ON_MINIMISE: &str = "pipOnMinimise";
const HOME_HIDDEN: &str = "homeHidden";
const HOME_ORDER: &str = "homeOrder";
const SPORTS_HIDDEN: &str = "sportsHidden";
const SPORTS_TEAMS: &str = "sportsTeams";
const FIRST_NAME: &str = "firstName";
const METADATA_SOURCE: &str = "metadataSource";

pub fn get_settings() -> Result<Settings> {
    let map = sql::get_settings()?;
    let settings = Settings {
        mpv_params: map.get(MPV_PARAMS).map(|s| s.to_string()),
        recording_path: map.get(RECORDING_PATH).map(|s| s.to_string()),
        use_stream_caching: map.get(USE_STREAM_CACHING).and_then(|s| s.parse().ok()),
        default_view: map.get(DEFAULT_VIEW).and_then(|s| s.parse().ok()),
        volume: map.get(VOLUME).and_then(|s| s.parse().ok()),
        refresh_on_start: map.get(REFRESH_ON_START).and_then(|s| s.parse().ok()),
        restream_port: map.get(RESTREAM_PORT).and_then(|s| s.parse().ok()),
        enable_tray_icon: if OS == "linux" {
            Some(false)
        } else {
            map.get(ENABLE_TRAY_ICON).and_then(|s| s.parse().ok())
        },
        zoom: map.get(ZOOM).and_then(|s| s.parse().ok()),
        default_sort: map.get(DEFAULT_SORT).and_then(|s| s.parse().ok()),
        enable_hwdec: map.get(ENABLE_HWDEC).and_then(|s| s.parse().ok()),
        always_ask_save: map.get(ALWAYS_ASK_SAVE).and_then(|s| s.parse().ok()),
        enable_gpu: map.get(ENABLE_GPU).and_then(|s| s.parse().ok()),
        embedded_player: map.get(EMBEDDED_PLAYER).and_then(|s| s.parse().ok()),
        start_section: map.get(START_SECTION).and_then(|s| s.parse().ok()),
        resume_channel: map.get(RESUME_CHANNEL).and_then(|s| s.parse().ok()),
        refresh_hours: map.get(REFRESH_HOURS).and_then(|s| s.parse().ok()),
        open_fullscreen: map.get(OPEN_FULLSCREEN).and_then(|s| s.parse().ok()),
        picture_shape: map.get(PICTURE_SHAPE).cloned(),
        start_volume: map.get(START_VOLUME).and_then(|s| s.parse().ok()),
        start_close_to_live: map.get(START_CLOSE_TO_LIVE).and_then(|s| s.parse().ok()),
        audio_language: map.get(AUDIO_LANGUAGE).cloned(),
        subtitle_language: map.get(SUBTITLE_LANGUAGE).cloned(),
        favorites_sort: map.get(FAVORITES_SORT).and_then(|s| s.parse().ok()),
        download_path: map.get(DOWNLOAD_PATH).cloned(),
        skip_buttons: map.get(SKIP_BUTTONS).and_then(|s| s.parse().ok()),
        pip_on_minimise: map.get(PIP_ON_MINIMISE).and_then(|s| s.parse().ok()),
        home_hidden: map.get(HOME_HIDDEN).cloned(),
        home_order: map.get(HOME_ORDER).cloned(),
        sports_hidden: map.get(SPORTS_HIDDEN).cloned(),
        sports_teams: map.get(SPORTS_TEAMS).cloned(),
        first_name: map.get(FIRST_NAME).cloned(),
        metadata_source: map.get(METADATA_SOURCE).cloned(),
    };
    Ok(settings)
}

pub fn update_settings(settings: Settings) -> Result<()> {
    let mut map: HashMap<String, Option<String>> = HashMap::with_capacity(13);

    map.insert(MPV_PARAMS.to_string(), settings.mpv_params);

    if let Some(recording_path) = settings.recording_path {
        map.insert(RECORDING_PATH.to_string(), Some(recording_path));
    }
    if let Some(use_stream_caching) = settings.use_stream_caching {
        map.insert(
            USE_STREAM_CACHING.to_string(),
            Some(use_stream_caching.to_string()),
        );
    }
    if let Some(default_view) = settings.default_view {
        map.insert(DEFAULT_VIEW.to_string(), Some(default_view.to_string()));
    }
    if let Some(volume) = settings.volume {
        map.insert(VOLUME.to_string(), Some(volume.to_string()));
    }
    if let Some(refresh_on_start) = settings.refresh_on_start {
        map.insert(
            REFRESH_ON_START.to_string(),
            Some(refresh_on_start.to_string()),
        );
    }
    if let Some(port) = settings.restream_port {
        map.insert(RESTREAM_PORT.to_string(), Some(port.to_string()));
    }
    if let Some(enable_tray) = settings.enable_tray_icon {
        map.insert(ENABLE_TRAY_ICON.to_string(), Some(enable_tray.to_string()));
    }
    if let Some(zoom) = settings.zoom {
        map.insert(ZOOM.to_string(), Some(zoom.to_string()));
    }
    if let Some(sort) = settings.default_sort {
        map.insert(DEFAULT_SORT.to_string(), Some(sort.to_string()));
    }
    if let Some(hwdec) = settings.enable_hwdec {
        map.insert(ENABLE_HWDEC.to_string(), Some(hwdec.to_string()));
    }
    if let Some(save) = settings.always_ask_save {
        map.insert(ALWAYS_ASK_SAVE.to_string(), Some(save.to_string()));
    }
    if let Some(gpu) = settings.enable_gpu {
        map.insert(ENABLE_GPU.to_string(), Some(gpu.to_string()));
    }
    if let Some(embedded) = settings.embedded_player {
        map.insert(EMBEDDED_PLAYER.to_string(), Some(embedded.to_string()));
    }
    // For these, empty is a choice too.
    let mut set = |key: &str, value: Option<String>| map.insert(key.to_string(), value);
    set(START_SECTION, settings.start_section.map(|x| x.to_string()));
    set(RESUME_CHANNEL, settings.resume_channel.map(|x| x.to_string()));
    set(REFRESH_HOURS, settings.refresh_hours.map(|x| x.to_string()));
    set(OPEN_FULLSCREEN, settings.open_fullscreen.map(|x| x.to_string()));
    set(PICTURE_SHAPE, settings.picture_shape);
    set(START_VOLUME, settings.start_volume.map(|x| x.to_string()));
    set(START_CLOSE_TO_LIVE, settings.start_close_to_live.map(|x| x.to_string()));
    set(AUDIO_LANGUAGE, settings.audio_language);
    set(SUBTITLE_LANGUAGE, settings.subtitle_language);
    set(FAVORITES_SORT, settings.favorites_sort.map(|x| x.to_string()));
    set(DOWNLOAD_PATH, settings.download_path);
    set(SKIP_BUTTONS, settings.skip_buttons.map(|x| x.to_string()));
    set(PIP_ON_MINIMISE, settings.pip_on_minimise.map(|x| x.to_string()));
    set(HOME_HIDDEN, settings.home_hidden);
    set(HOME_ORDER, settings.home_order);
    set(SPORTS_HIDDEN, settings.sports_hidden);
    set(SPORTS_TEAMS, settings.sports_teams);
    set(FIRST_NAME, settings.first_name);
    set(METADATA_SOURCE, settings.metadata_source);
    sql::update_settings(map)?;
    Ok(())
}

/// Where recordings go: the chosen folder, or Mango IPTV Player's own in Videos.
pub fn get_recording_folder() -> Result<String> {
    match get_settings()?.recording_path {
        Some(folder) => Ok(folder),
        None => get_default_record_path(),
    }
}

pub fn get_download_folder() -> Result<String> {
    if let Some(folder) = get_settings()?.download_path {
        return Ok(folder);
    }
    let folder = std::path::Path::new(&get_recording_folder()?).join("Downloads");
    Ok(folder.to_string_lossy().to_string())
}

/// How many bytes still fit on the disk that a folder is on, or will be.
#[cfg(target_os = "macos")]
pub fn get_free_space(folder: &str) -> Option<u64> {
    crate::mac_system::get_free_space(std::path::Path::new(folder).ancestors().find(|x| x.is_dir())?)
}

/// How many bytes still fit on the disk that a folder is on, or will be.
#[cfg(not(target_os = "macos"))]
pub fn get_free_space(folder: &str) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let folder = std::path::Path::new(folder).ancestors().find(|x| x.is_dir())?;
    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    let none = std::ptr::null_mut();
    let found = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, none, none) };
    (found != 0).then_some(free)
}

pub fn open_saved_folder(app: &AppHandle, downloads: bool) -> Result<()> {
    let folder = if downloads { get_download_folder()? } else { get_recording_folder()? };
    // A chosen folder can be deleted, or be on a drive that isn't plugged in.
    std::fs::create_dir_all(&folder).with_context(|| format!("{folder} can't be found"))?;
    explorer::open_folder(app, std::path::Path::new(&folder))
}

/// Opens the folder a recording or download is in, with that file selected.
pub fn show_file(app: &AppHandle, path: &str) -> Result<()> {
    let path = std::path::absolute(path)?;
    if !path.is_file() {
        // Moved or deleted since.
        let folder = path.parent().filter(|folder| folder.is_dir());
        return explorer::open_folder(app, folder.context("The folder can't be found")?);
    }
    explorer::show_file(app, &path)
}

fn get_default_record_path() -> Result<String> {
    let user_dirs = UserDirs::new().context("Failed to get user dirs")?;
    let mut path = user_dirs
        .video_dir()
        .context("No videos dir in ~, please set a recording path in Settings")?
        .to_owned();
    path.push(crate::app_dirs::APP_NAME);
    std::fs::create_dir_all(&path)?;
    Ok(path.to_string_lossy().to_string())
}
