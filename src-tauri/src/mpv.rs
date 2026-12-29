use crate::settings::get_recording_folder;
use crate::types::{AppState, ChannelHttpHeaders, Source};
use crate::utils::{find_macos_bin, get_bin, is_ts_stream};
use crate::{log, sql};
use crate::{
    media_type,
    settings::get_settings,
    types::{Channel, Settings},
};
use anyhow::{Context, Result};
use chrono::Local;

use std::sync::LazyLock;
use std::{env::consts::OS, path::Path, process::Stdio};
use tauri::State;
use tokio::{process::Command, sync::Mutex};
use tokio_util::sync::CancellationToken;

const ARG_SAVE_POSITION_ON_QUIT: &str = "--save-position-on-quit";
const ARG_CACHE: &str = "--cache=";
const ARG_NO: &str = "no";
const ARG_RECORD: &str = "--stream-record=";
const ARG_TITLE: &str = "--title=";
const ARG_MSG_LEVEL: &str = "--msg-level=all=error";
const ARG_YTDLP_PATH: &str = "--script-opts=ytdl_hook-ytdl_path=";
const ARG_VOLUME: &str = "--volume=";
const ARG_HTTP_HEADERS: &str = "--http-header-fields=";
const ARG_USER_AGENT: &str = "--user-agent=";
const ARG_IGNORE_SSL: &str = "--ytdl-raw-options=no-check-certificates=True";
const ARG_LOOP_PLAYLIST: &str = "--loop-playlist=inf";
const ARG_RECONNECT: &str = r#"--stream-lavf-o=reconnect_on_network_error=1,reconnect_on_http_error="429,5xx",reconnect_delay_max=7"#;
const RECONNECT_TS: &str = ",reconnect=1,reconnect_streamed=1,reconnect_at_eof=1";
const ARG_DISABLE_CURL: &str = "--curl-enabled=no";
/// Seconds of the stream that are looked at before it plays, instead of 5. Everything in it is announced at its start, but the player
/// otherwise waits for a bit of all of it, also of sound or subtitles that are silent. Not in safe mode.
const ARG_SHORT_ANALYSIS: &str = "--demuxer-lavf-analyzeduration=1";
const ARG_NO_TLS_VERIFY: &str = "--tls-verify=no";
const ARG_HWDEC: &str = "--hwdec=auto";
const ARG_GPU_NEXT: &str = "--vo=gpu-next";
const ARG_GPU_PROFILE_HIGH_QUALITY: &str = "--profile=high-quality";
const ARG_NO_RESUME_PLAYBACK: &str = "--no-resume-playback";
const ARG_END_OF_OPTIONS: &str = "--";
const MPV_BIN_NAME: &str = "mpv";
pub(crate) const ARG_PROXY: &str = "--http-proxy=";
const ARG_YTDLP_PROXY: &str = "--ytdl-raw-options-append=proxy=";
const YTDLP_BIN_NAME: &str = "yt-dlp";
const HTTP_ORIGIN: &str = "origin:";
const HTTP_REFERRER: &str = "referer:";
static MPV_PATH: LazyLock<String> = LazyLock::new(|| get_bin(MPV_BIN_NAME));
static YTDLP_PATH: LazyLock<String> = LazyLock::new(|| find_macos_bin(YTDLP_BIN_NAME));

static HAS_CURL_OPTION: LazyLock<bool> = LazyLock::new(|| {
    std::process::Command::new(MPV_PATH.as_str())
        .args(["--no-config", ARG_DISABLE_CURL, "--version"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
});

/// Finds out beforehand what the first video would otherwise have to wait for.
pub fn warm_up() {
    std::thread::spawn(|| {
        LazyLock::force(&HAS_CURL_OPTION);
        #[cfg(target_os = "macos")]
        if let Err(e) = crate::mac_mpv::functions() {
            crate::log::log(format!("{e:#}"));
        }
    });
}

pub async fn play(
    channel: Channel,
    record: bool,
    record_path: Option<String>,
    safe_mode: bool,
    state: State<'_, Mutex<AppState>>,
) -> Result<()> {
    let source = channel
        .source_id
        .and_then(|id| {
            sql::get_source_from_id(id)
                .with_context(|| format!("failed to fetch source with id {}", id))
                .ok()
        })
        .or(None);
    let record_path = if record { Some(get_record_path(record_path)?) } else { None };
    let args = get_play_args(&channel, record, record_path.clone(), safe_mode, &source)?;

    if let Some(source) = source.as_ref() {
        crate::utils::check_room(source, false, &state).await?;
        _ = crate::utils::handle_max_streams(source, &state)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }

    let mut cmd = Command::new(MPV_PATH.clone());
    cmd.args(args).stdout(Stdio::null()).kill_on_drop(true);

    #[cfg(target_os = "linux")]
    cmd.env_remove(crate::utils::NVIDIA_FIX_WAYLAND_ENV_VAR);

    let mut cmd = cmd.spawn()?;

    let token = CancellationToken::new();
    let channel_id = channel.id.context("no channel id")?;
    if let Some(source_id) = source.as_ref().and_then(|s| s.id) {
        _ = crate::utils::insert_play_token(
            source_id,
            channel_id.to_string(),
            token.clone(),
            &state,
        )
        .await
        .map_err(|e| log::log(format!("{:?}", e)));
    }
    if let Some(source) = source.as_ref() {
        crate::utils::pause_downloads(source, &state).await;
    }
    let result: Result<()> = tokio::select! {
        status = cmd.wait() => {
            let status = status?;
            if status.success() {
                Ok(())
            } else {
                Err(anyhow::anyhow!("mpv failed: {status}"))
            }
        },
        _ = token.cancelled() => {
            cmd.kill().await?;
            Ok(())
        }
    };

    if let Some(path) = record_path.map(std::path::PathBuf::from).filter(|x| x.exists()) {
        _ = crate::saved::add_recording(&path, &channel.name, false, channel.image.as_deref())
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    if let Some(source_id) = source.as_ref().and_then(|s| s.id) {
        _ = crate::utils::remove_from_play_stop(state, &source_id, &channel_id.to_string())
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    result
}

pub async fn cancel_play(
    source_id: i64,
    key: String,
    state: State<'_, Mutex<AppState>>,
) -> Result<()> {
    log::log(format!("Cancelling play for channel: {}", key));
    let token = crate::utils::remove_from_play_stop(state, &source_id, &key).await?;
    let token = token.context("no channel found")?;
    token.cancel();
    Ok(())
}

pub(crate) fn get_play_args(
    channel: &Channel,
    record: bool,
    record_path: Option<String>,
    safe_mode: bool,
    source: &Option<Source>,
) -> Result<Vec<String>> {
    let mut args = Vec::new();
    let settings = get_settings()?;
    let headers = sql::get_channel_headers_by_id(channel.id.context("no channel id?")?)?;
    if channel.episode_num.is_some() {
        args.push(ARG_NO_RESUME_PLAYBACK.to_string());
    }
    if channel.media_type != media_type::LIVESTREAM {
        args.push(ARG_SAVE_POSITION_ON_QUIT.to_string());
    }
    if settings.use_stream_caching == Some(false) {
        let stream_caching_arg = format!("{ARG_CACHE}{ARG_NO}",);
        args.push(stream_caching_arg);
    }
    if settings.enable_hwdec.unwrap_or(true) {
        args.push(ARG_HWDEC.to_string());
    }
    if settings.enable_gpu.unwrap_or(false) {
        args.push(ARG_GPU_NEXT.to_string());
        args.push(ARG_GPU_PROFILE_HIGH_QUALITY.to_string());
    }
    if record {
        args.push(format!("{ARG_RECORD}{}", get_record_path(record_path)?));
    }
    if OS == "macos" && *MPV_PATH != MPV_BIN_NAME {
        args.push(format!("{}{}", ARG_YTDLP_PATH, *YTDLP_PATH));
    }
    args.push(format!("{}{}", ARG_TITLE, crate::edits::get_name(channel)));
    args.push(ARG_MSG_LEVEL.to_string());
    args.push(ARG_NO_TLS_VERIFY.to_string());
    if *HAS_CURL_OPTION {
        args.push(ARG_DISABLE_CURL.to_string());
    }
    let mut reconnect = ARG_RECONNECT.to_string();
    if channel.media_type == media_type::LIVESTREAM {
        if !record {
            args.push(ARG_LOOP_PLAYLIST.to_string());
        }
        let url = channel.url.as_deref().context("no url")?;
        let source_url = source.as_ref().and_then(|s| s.url.as_deref());
        if !safe_mode && is_ts_stream(url, source_url) {
            reconnect.push_str(RECONNECT_TS);
            args.push(ARG_SHORT_ANALYSIS.to_string());
        }
    }
    args.push(reconnect);
    args.extend(get_languages(&settings));
    if let Some(volume) = settings.volume {
        args.push(format!("{ARG_VOLUME}{volume}"));
    }
    if headers.is_some() || source.is_some() {
        set_headers(headers, &mut args, source);
    }
    if let Some(mpv_params) = settings.mpv_params {
        #[cfg(not(target_os = "windows"))]
        let mut params = shell_words::split(&mpv_params)?;
        #[cfg(target_os = "windows")]
        let mut params = winsplit::split(&mpv_params);
        args.append(&mut params);
    }
    crate::vpn::check_address(channel.url.as_deref().context("no url")?)?;
    // After the owner's own options, so those can't go around it.
    if let Some(proxy) = crate::vpn::get_proxy()? {
        args.push(format!("{ARG_PROXY}{proxy}"));
        args.push(format!("{ARG_YTDLP_PROXY}{proxy}"));
    }
    args.push(ARG_END_OF_OPTIONS.to_string());
    args.push(channel.url.clone().context("no url")?);
    if channel.episode_num.is_some() {
        for url in sql::find_all_episodes_after(channel)?.into_iter().filter_map(|x| x.url) {
            args.push(url);
        }
    }
    Ok(args)
}

/// The languages chosen in the settings.
fn get_languages(settings: &Settings) -> Vec<String> {
    let mut args = Vec::new();
    let is_code = |x: &&str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
    if let Some(language) = settings.audio_language.as_deref().filter(is_code) {
        args.push(format!("--alang={language}"));
    }
    match settings.subtitle_language.as_deref().filter(is_code) {
        Some("no") => args.push("--sid=no".to_string()),
        Some(language) => args.push(format!("--slang={language}")),
        None => {}
    }
    args
}

/// The file to record to: the chosen one, or a new one in the recordings folder.
pub(crate) fn get_record_path(chosen: Option<String>) -> Result<String> {
    if let Some(path) = chosen {
        return Ok(path);
    }
    Ok(get_path(get_recording_folder()?))
}

fn set_headers(
    headers: Option<ChannelHttpHeaders>,
    args: &mut Vec<String>,
    source: &Option<Source>,
) {
    let headers = headers.unwrap_or_default();
    let mut headers_vec: Vec<String> = Vec::with_capacity(2);
    if let Some(origin) = headers.http_origin {
        headers_vec.push(format!("{HTTP_ORIGIN}{origin}"));
    }
    if let Some(referrer) = headers.referrer {
        headers_vec.push(format!("{HTTP_REFERRER}{referrer}"));
    }
    if let Some(user_agent) = headers
        .user_agent
        .or_else(|| source.as_ref().and_then(|f| f.stream_user_agent.clone()))
    {
        args.push(format!("{ARG_USER_AGENT}{user_agent}"));
    }
    if let Some(ignore_ssl) = headers.ignore_ssl {
        if ignore_ssl == true {
            args.push(ARG_IGNORE_SSL.to_string());
        }
    }
    if headers_vec.len() > 0 {
        let headers = headers_vec.join(",");
        args.push(format!("{ARG_HTTP_HEADERS}{headers}"));
    }
}

fn get_path(path_str: String) -> String {
    let path = Path::new(&path_str);
    let path = path.join(get_file_name());
    return path.to_string_lossy().to_string();
}

fn get_file_name() -> String {
    let current_time = Local::now();
    let formatted_time = current_time.format("%Y-%m-%d-%H-%M-%S").to_string();
    format!("{formatted_time}.mp4")
}
