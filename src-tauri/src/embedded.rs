//! Plays a stream inside the main window through libmpv.
//!
//! mpv draws behind the web page, which turns transparent while a video is on.
//! The page never talks to mpv directly: everything goes through `play_embedded`.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_libmpv::{MpvConfig, MpvExt};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::types::{AppState, Channel};
use crate::{log, mpv, sql, utils};

const WINDOW: &str = "main";
const READY_EVENT: &str = "embedded-video-ready";
const POLL: Duration = Duration::from_millis(250);
/// mpv reports "idle" for a moment before it starts opening a stream.
const IDLE_POLLS_BEFORE_END: u32 = 4;
/// Live streams retry forever, so a broken one would otherwise never report a problem.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(debug_assertions)]
const POLLS_PER_STATS: u32 = 20;

pub async fn play(
    app: AppHandle,
    channel: Channel,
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

    let result = run(&app, options, urls, token).await;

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
    token: CancellationToken,
) -> Result<()> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || start(&app_clone, options, urls)).await??;

    let started = Instant::now();
    let mut ready = false;
    let mut idle_polls = 0;
    #[cfg(debug_assertions)]
    let mut polls = 0;
    loop {
        tokio::select! {
            _ = token.cancelled() => return Ok(()),
            _ = tokio::time::sleep(POLL) => {}
        }
        let app_clone = app.clone();
        let (idle, has_video) = tauri::async_runtime::spawn_blocking(move || {
            (
                get_flag(&app_clone, "idle-active"),
                get_flag(&app_clone, "vo-configured"),
            )
        })
        .await?;
        // The player is gone, for example because the window was closed.
        let Some(idle) = idle else { return Ok(()) };

        if !ready && has_video == Some(true) {
            ready = true;
            app.emit_to(WINDOW, READY_EVENT, ())?;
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

fn start(app: &AppHandle, options: Vec<(String, String)>, urls: Vec<String>) -> Result<()> {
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
    for (i, url) in urls.iter().enumerate() {
        let mode = if i == 0 { "replace" } else { "append" };
        player
            .command("loadfile", &vec![json!(url), json!(mode)], WINDOW)
            .map_err(|_| anyhow!("Failed to load the stream"))?;
    }
    Ok(())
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
    use super::split_args;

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
