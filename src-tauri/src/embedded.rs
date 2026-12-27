//! Plays a stream inside the main window through libmpv.
//!
//! mpv draws behind the web page, which turns transparent while a video is on.
//! The page never talks to mpv directly: everything goes through `play_embedded`.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_libmpv::{MpvConfig, MpvExt};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::types::{AppState, Channel};
use crate::{log, mpv, sql, utils};

const WINDOW: &str = "main";
const READY_EVENT: &str = "embedded-video-ready";
const STATE_EVENT: &str = "embedded-video-state";
const POLL: Duration = Duration::from_millis(250);
/// mpv reports "idle" for a moment before it starts opening a stream.
const IDLE_POLLS_BEFORE_END: u32 = 4;
/// How much already watched video stays in memory for rewinding.
const REWIND_BUFFER: &str = "768MiB";
/// Larger than the rewind buffer: after rewinding, all of that is ahead of the viewer again,
/// and mpv stops reading the stream once this is full.
const AHEAD_BUFFER: &str = "1GiB";
/// Keeps seeks just inside the buffer, as going past its edges would restart the stream.
const SEEK_MARGIN: f64 = 1.0;
/// Live streams retry forever, so a broken one would otherwise never report a problem.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(debug_assertions)]
const POLLS_PER_STATS: u32 = 20;

/// The only things the page may change on the player.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "name", content = "value", rename_all = "lowercase")]
pub enum PlayerSetting {
    Pause(bool),
    Volume(f64),
    Mute(bool),
    Audio(i64),
    /// `None` turns subtitles off.
    Subtitle(Option<i64>),
}

impl PlayerSetting {
    fn to_property(&self) -> (&'static str, String) {
        let yes_no = |on: bool| if on { "yes" } else { "no" }.to_string();
        match self {
            Self::Pause(on) => ("pause", yes_no(*on)),
            Self::Volume(volume) => ("volume", volume.clamp(0.0, 100.0).to_string()),
            Self::Mute(on) => ("mute", yes_no(*on)),
            Self::Audio(id) => ("aid", id.to_string()),
            Self::Subtitle(id) => ("sid", id.map_or("no".to_string(), |id| id.to_string())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct PlayerState {
    paused: bool,
    volume: f64,
    tracks: Vec<Track>,
    /// Whole seconds that can be rewound, and that playback is behind the newest video.
    rewindable: i64,
    behind: i64,
}

#[derive(Debug, Default, Deserialize)]
struct CacheState {
    #[serde(default, rename = "seekable-ranges")]
    ranges: Vec<CacheRange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
struct CacheRange {
    start: f64,
    end: f64,
}

impl CacheRange {
    /// Where a skip of `seconds` lands without leaving the buffer.
    fn target(&self, position: f64, seconds: f64) -> f64 {
        let first = self.start + SEEK_MARGIN;
        let last = (self.end - SEEK_MARGIN).max(first);
        (position + seconds).clamp(first, last)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Track {
    id: i64,
    #[serde(rename(deserialize = "type"))]
    kind: String,
    title: Option<String>,
    lang: Option<String>,
    #[serde(default)]
    selected: bool,
}

pub async fn set(app: AppHandle, setting: PlayerSetting) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || apply(&app, &setting)).await?
}

fn apply(app: &AppHandle, setting: &PlayerSetting) -> Result<()> {
    let (name, value) = setting.to_property();
    app.mpv()
        .set_property(name, &json!(value), WINDOW)
        .map_err(|e| anyhow!("Failed to change {name}: {e}"))
}

/// Skips within the video that is still in memory. Negative goes back.
pub async fn skip(app: AppHandle, seconds: f64) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some((position, range)) = get_buffer(&app) else {
            return Ok(());
        };
        let target = range.target(position, seconds);
        app.mpv()
            .command("seek", &vec![json!(target), json!("absolute+exact")], WINDOW)
            .map_err(|e| anyhow!("Failed to skip: {e}"))
    })
    .await?
}

/// The current position and the stretch of buffered video around it.
fn get_buffer(app: &AppHandle) -> Option<(f64, CacheRange)> {
    let get = |name: &str, format: &str| {
        app.mpv()
            .get_property(name.to_string(), format.to_string(), WINDOW)
            .ok()
    };
    let position = get("time-pos", "double")?.as_f64()?;
    let cache = get("demuxer-cache-state", "string")?;
    let cache: CacheState = serde_json::from_str(cache.as_str()?).ok()?;
    let range = cache
        .ranges
        .into_iter()
        .find(|r| r.start - SEEK_MARGIN <= position && position <= r.end + SEEK_MARGIN)?;
    Some((position, range))
}

pub fn set_fullscreen(app: &AppHandle, fullscreen: bool) -> Result<()> {
    let window = app.get_webview_window(WINDOW).context("no main window")?;
    window.set_fullscreen(fullscreen)?;
    Ok(())
}

pub async fn play(
    app: AppHandle,
    channel: Channel,
    initial: Vec<PlayerSetting>,
    state: State<'_, Mutex<AppState>>,
) -> Result<()> {
    let source = channel
        .source_id
        .and_then(|id| sql::get_source_from_id(id).ok());
    let args = mpv::get_play_args(&channel, false, None, false, &source)?;
    let (options, urls) = split_args(args);
    let channel_id = channel.id.context("no channel id")?.to_string();
    let source_id = source.as_ref().and_then(|s| s.id);

    if let Some(source) = source.as_ref() {
        _ = utils::handle_max_streams(source, &state)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    let token = CancellationToken::new();
    if let Some(source_id) = source_id {
        _ = utils::insert_play_token(source_id, channel_id.clone(), token.clone(), &state)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }

    let result = run(&app, options, urls, initial, token).await;

    let app_clone = app.clone();
    let destroyed =
        tauri::async_runtime::spawn_blocking(move || app_clone.mpv().destroy(WINDOW)).await;
    if let Ok(Err(e)) = destroyed {
        log::log(format!("Failed to close embedded player: {e}"));
    }
    #[cfg(debug_assertions)]
    report_problems();
    if let Some(source_id) = source_id {
        _ = utils::remove_from_play_stop(state, &source_id, &channel_id)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    result
}

async fn run(
    app: &AppHandle,
    options: Vec<(String, String)>,
    urls: Vec<String>,
    initial: Vec<PlayerSetting>,
    token: CancellationToken,
) -> Result<()> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || start(&app_clone, options, urls, initial))
        .await??;

    let started = Instant::now();
    let mut ready = false;
    let mut idle_polls = 0;
    let mut last_state = None;
    #[cfg(debug_assertions)]
    let mut polls = 0;
    loop {
        tokio::select! {
            _ = token.cancelled() => return Ok(()),
            _ = tokio::time::sleep(POLL) => {}
        }
        let app_clone = app.clone();
        let (idle, has_video, player_state) = tauri::async_runtime::spawn_blocking(move || {
            (
                get_flag(&app_clone, "idle-active"),
                get_flag(&app_clone, "vo-configured"),
                get_state(&app_clone),
            )
        })
        .await?;
        // The player is gone, for example because the window was closed.
        let Some(idle) = idle else { return Ok(()) };

        if !ready && has_video == Some(true) {
            ready = true;
            app.emit_to(WINDOW, READY_EVENT, ())?;
        }
        if player_state.is_some() && player_state != last_state {
            app.emit_to(WINDOW, STATE_EVENT, &player_state)?;
            last_state = player_state;
        }
        if !ready && started.elapsed() > OPEN_TIMEOUT {
            bail!("The stream did not start within 30 seconds");
        }
        idle_polls = if idle { idle_polls + 1 } else { 0 };
        if idle_polls >= IDLE_POLLS_BEFORE_END {
            if ready {
                return Ok(());
            }
            bail!("The stream could not be opened");
        }
        #[cfg(debug_assertions)]
        {
            polls += 1;
            if polls % POLLS_PER_STATS == 0 {
                let app_clone = app.clone();
                _ = tauri::async_runtime::spawn_blocking(move || print_stats(&app_clone)).await;
            }
        }
    }
}

fn start(
    app: &AppHandle,
    options: Vec<(String, String)>,
    urls: Vec<String>,
    initial: Vec<PlayerSetting>,
) -> Result<()> {
    // Only options every libmpv build knows: one unknown option here stops mpv from starting.
    #[cfg_attr(not(debug_assertions), allow(unused_mut))]
    let mut config: MpvConfig = serde_json::from_value(json!({
        "initialOptions": {
            "vo": "gpu-next",
            "hwdec": "auto-safe",
            "keepaspect": "yes",
            "osc": "no",
            "input-default-bindings": "no",
            "input-vo-keyboard": "no",
            "demuxer-max-back-bytes": REWIND_BUFFER,
            "demuxer-max-bytes": AHEAD_BUFFER,
            "demuxer-donate-buffer": "no",
        }
    }))?;
    #[cfg(debug_assertions)]
    if let Some(path) = debug_log_path() {
        config
            .initial_options
            .insert("log-file".to_string(), json!(path));
    }
    let player = app.mpv();
    player
        .init(config, WINDOW)
        .map_err(|e| anyhow!("Failed to start the embedded player: {e}"))?;

    // get_play_args only turns curl off when the separately installed mpv has it.
    let curl_off = ("curl-enabled".to_string(), "no".to_string());
    for (name, value) in std::iter::once(curl_off).chain(options) {
        let result = if name == "profile" {
            player.command("apply-profile", &vec![json!(value)], WINDOW)
        } else {
            player.set_property(&name, &json!(value), WINDOW)
        };
        // Values can hold private headers, so only the name is logged.
        if result.is_err() {
            log::log(format!("Embedded player ignored mpv option '{name}'"));
        }
    }
    for setting in &initial {
        apply(app, setting)?;
    }
    for (i, url) in urls.iter().enumerate() {
        let mode = if i == 0 { "replace" } else { "append" };
        player
            .command("loadfile", &vec![json!(url), json!(mode)], WINDOW)
            .map_err(|_| anyhow!("Failed to load the stream"))?;
    }
    Ok(())
}

fn get_state(app: &AppHandle) -> Option<PlayerState> {
    let get = |name: &str, format: &str| {
        app.mpv()
            .get_property(name.to_string(), format.to_string(), WINDOW)
            .ok()
    };
    // Read as text (JSON): libmpv-wrapper 0.1.1 corrupts memory when asked for the "node" format.
    let tracks = get("track-list", "string")
        .and_then(|v| serde_json::from_str::<Vec<Value>>(v.as_str()?).ok());
    let (rewindable, behind) = get_buffer(app)
        .map(|(position, range)| (position - range.start, range.end - position))
        .unwrap_or_default();
    Some(PlayerState {
        rewindable: rewindable.max(0.0) as i64,
        behind: behind.max(0.0) as i64,
        paused: get("pause", "flag")?.as_bool()?,
        volume: get("volume", "double")?.as_f64()?,
        tracks: tracks
            .unwrap_or_default()
            .into_iter()
            .filter_map(|track| serde_json::from_value::<Track>(track).ok())
            .filter(|track| track.kind == "audio" || track.kind == "sub")
            .collect(),
    })
}

fn get_flag(app: &AppHandle, name: &str) -> Option<bool> {
    app.mpv()
        .get_property(name.to_string(), "flag".to_string(), WINDOW)
        .ok()
        .as_ref()
        .and_then(Value::as_bool)
}

/// Smoothness figures for development builds. Never print the stream address here.
#[cfg(debug_assertions)]
fn print_stats(app: &AppHandle) {
    let stats: Vec<String> = [
        "width",
        "height",
        "container-fps",
        "estimated-vf-fps",
        "display-fps",
        "hwdec-current",
        "frame-drop-count",
        "decoder-frame-drop-count",
        "mistimed-frame-count",
        "avsync",
        "osd-width",
        "osd-height",
    ]
    .iter()
    .map(|name| {
        let value = app
            .mpv()
            .get_property(name.to_string(), "string".to_string(), WINDOW)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "-".to_string());
        format!("{name}={value}")
    })
    .collect();
    eprintln!("[embedded stats] {}", stats.join(" "));
}

#[cfg(debug_assertions)]
fn debug_log_path() -> Option<std::path::PathBuf> {
    let dir = crate::app_dirs::project_dirs().ok()?.cache_dir().join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("embedded-debug.log"))
}

/// Prints mpv's warnings with addresses removed, then deletes its log, which holds the login.
#[cfg(debug_assertions)]
fn report_problems() {
    let Some(path) = debug_log_path() else { return };
    let text = std::fs::read(&path).unwrap_or_default();
    _ = std::fs::remove_file(&path);
    let Ok(address) = regex::Regex::new(r"[a-zA-Z]+://\S+") else {
        return;
    };
    String::from_utf8_lossy(&text)
        .lines()
        .filter(|l| l.contains("[e][") || l.contains("[w][") || l.contains("[f]["))
        .take(40)
        .for_each(|l| eprintln!("[embedded problem] {}", address.replace_all(l, "<address>")));
}

/// Turns mpv command line arguments into option names and values, plus the addresses to play.
fn split_args(args: Vec<String>) -> (Vec<(String, String)>, Vec<String>) {
    let mut options = Vec::new();
    let mut args = args.into_iter();
    for arg in args.by_ref() {
        if arg == "--" {
            break;
        }
        let Some(arg) = arg.strip_prefix("--") else {
            continue;
        };
        let option = match arg.split_once('=') {
            Some((name, value)) => (name.to_string(), value.to_string()),
            None => match arg.strip_prefix("no-") {
                Some(name) => (name.to_string(), "no".to_string()),
                None => (arg.to_string(), "yes".to_string()),
            },
        };
        options.push(option);
    }
    (options, args.collect())
}

#[cfg(test)]
mod test_embedded {
    use super::{CacheRange, CacheState, PlayerSetting, split_args};

    #[test]
    fn skips_stay_inside_the_buffer() {
        let json = r#"{"cache-end":90.0,"seekable-ranges":[{"start":30.0,"end":90.0}]}"#;
        let cache: CacheState = serde_json::from_str(json).unwrap();
        let range = CacheRange {
            start: 30.0,
            end: 90.0,
        };
        assert_eq!(cache.ranges, [range]);
        assert_eq!(range.target(60.0, -10.0), 50.0);
        assert_eq!(range.target(35.0, -10.0), 31.0);
        assert_eq!(range.target(85.0, 10.0), 89.0);
        let tiny = CacheRange {
            start: 5.0,
            end: 5.5,
        };
        assert_eq!(tiny.target(5.0, -10.0), 6.0);
    }

    #[test]
    fn page_settings_become_mpv_properties() {
        let cases = [
            (r#"{"name":"pause","value":true}"#, ("pause", "yes")),
            (r#"{"name":"volume","value":250}"#, ("volume", "100")),
            (r#"{"name":"audio","value":2}"#, ("aid", "2")),
            (r#"{"name":"subtitle","value":3}"#, ("sid", "3")),
            (r#"{"name":"subtitle","value":null}"#, ("sid", "no")),
        ];
        for (page, (name, value)) in cases {
            let setting: PlayerSetting = serde_json::from_str(page).unwrap();
            assert_eq!(setting.to_property(), (name, value.to_string()));
        }
        assert!(
            serde_json::from_str::<PlayerSetting>(r#"{"name":"log-file","value":"x"}"#).is_err()
        );
    }

    #[test]
    fn splits_options_and_urls() {
        let args = [
            "--cache=no",
            "--no-resume-playback",
            "--save-position-on-quit",
            "--stream-lavf-o=a=1,b=2",
            "--",
            "http://example.test/a",
            "--not-an-option",
        ];
        let (options, urls) = split_args(args.iter().map(|s| s.to_string()).collect());
        let expected = [
            ("cache", "no"),
            ("resume-playback", "no"),
            ("save-position-on-quit", "yes"),
            ("stream-lavf-o", "a=1,b=2"),
        ];
        assert_eq!(
            options,
            expected.map(|(k, v)| (k.to_string(), v.to_string()))
        );
        assert_eq!(urls, ["http://example.test/a", "--not-an-option"]);
    }
}
