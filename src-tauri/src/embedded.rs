//! Plays up to four streams inside the main window through libmpv.
//!
//! mpv draws behind the web page, which turns transparent while a video is on.
//! The page never talks to mpv directly: everything goes through
//! the `*_embedded` commands.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
#[cfg(not(target_os = "macos"))]
use tauri_plugin_libmpv::{MpvConfig, MpvExt};
use tokio::sync::{Mutex, watch};
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "macos")]
use crate::mac_mpv::{MpvConfig, MpvExt};
use crate::types::{AppState, Channel};
use crate::video_area::{self, Area};
use crate::{app_dirs, log, media_type, mpv, progress, scheduled, speaker, sql, utils, vpn};

const WINDOW: &str = "main";
/// Matches `ENDED` in player.service.ts
const ENDED: &str = "Nothing is playing";
const STATE_EVENT: &str = "embedded-video-state";
const POLL: Duration = Duration::from_millis(250);
/// Until there is a picture.
const POLL_OPENING: Duration = Duration::from_millis(50);
/// mpv reports "idle" for a moment before it starts opening a stream.
const IDLE_POLLS_BEFORE_END: u32 = 4;
/// What "hwdec=auto" becomes. With mpv 0.42, d3d11va drops half the frames of 4K channels on
/// some older cards. dxva2 drops none and the colours, also of HDR, are the same.
const HARDWARE_DECODING: &str = if cfg!(windows) {
    "dxva2,auto-safe"
} else if cfg!(target_os = "macos") {
    "videotoolbox"
} else {
    "auto-safe"
};
/// How much already watched video stays in memory for rewinding, in MiB.
const REWIND_BUFFER: u64 = 768;
const MIN_REWIND_BUFFER: u64 = 128;
/// The part of the PC's memory that this may be, as PCs with little of it would get slow. All of it from 18 GB.
const REWIND_SHARE: u64 = 24;
/// Keeps seeks just inside the buffer, as going past its edges would restart the stream.
const SEEK_MARGIN: f64 = 1.0;
/// Providers begin with about half a minute of stored video. This much of it is kept when starting
/// close to live: enough for the 8 to 14 seconds between two bursts.
const CLOSE_TO_LIVE_SECS: f64 = 15.0;
/// On a slow line, or with 4K, part of the stored video only arrives while it already plays. It's all in once this long goes by with
/// hardly more than what was broadcast meanwhile.
const STORED_IS_IN_AFTER: Duration = Duration::from_secs(2);
const HARDLY_MORE: f64 = 1.5;
/// By then, it's too slow for that.
const WAIT_FOR_REST: Duration = Duration::from_secs(20);
/// Nothing new for this long while opening means that it's all in.
const STORED_PAUSE: Duration = Duration::from_millis(200);
/// Skipping less isn't worth the jump.
const MIN_START_SKIP_SECS: f64 = 4.0;
/// How long to wait for the stored video at most, once there is a picture. What comes later is skipped then.
const WAIT_FOR_STORED: Duration = Duration::from_millis(800);
/// Live streams retry forever, so a broken one would otherwise never report a problem.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// Normally it takes 1 to 3 seconds before something arrives. After this, the VPN may be the reason.
const NOTHING_AFTER: Duration = Duration::from_secs(10);
/// A recording has stalled when this many more seconds played than were in the buffer when its
/// file last grew. Well above what mpv holds back before writing.
const STALLED_SECONDS: f64 = 4.0;
/// Less than this at the end of a recording isn't worth cutting off.
const MIN_CUT_SECS: f64 = 1.0;
/// How often, and for how long, a live channel that dropped out is tried again.
/// Long enough for a video to have started over.
const REROUTE_TIME: Duration = Duration::from_secs(2);
const RECONNECT_EVERY: Duration = Duration::from_secs(3);
const RECONNECT_FOR: Duration = Duration::from_secs(120);
/// How long to wait for mpv to finish writing a recording. It only does so when the next bit of
/// the stream arrives, and some providers send those 10 seconds apart.
const SAVE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long closing the app may be held up by videos that are still playing.
const STOP_TIMEOUT: Duration = Duration::from_secs(8);
/// How often the place in a film is saved, in case the PC goes off.
const SAVE_PLACE_EVERY: Duration = Duration::from_secs(10);
/// After the next episode has begun, mpv can still give the place in the last one for a moment.
const SETTLE_EPISODE: Duration = Duration::from_secs(2);
/// Less than this was only a look, and doesn't count as watched.
const STARTED_AFTER: Duration = Duration::from_secs(60);
const PROGRESS_EVENT: &str = "progress";
const FIND_CUT_EVERY: Duration = Duration::from_millis(60);
const FIND_CUT_FOR: Duration = Duration::from_secs(8);
#[cfg(debug_assertions)]
const POLLS_PER_STATS: u32 = 20;

/// Names for the players that can run at once.
const SLOTS: [&str; 4] = ["video-1", "video-2", "video-3", "video-4"];
/// From this many on, they get less memory each.
const MANY: usize = 3;
/// How often to look whether the ones that had to stop are gone.
const CHECK_CLOSED_EVERY: Duration = Duration::from_millis(15);
/// Held while a stream plays, so the next one in that slot waits until the last has closed.
static TURNS: [Mutex<()>; 4] = [const { Mutex::const_new(()) }; 4];
/// Streams that are playing, waiting to play or closing.
static ACTIVE: StdMutex<Vec<Arc<Active>>> = StdMutex::new(Vec::new());

pub(crate) struct Active {
    pub(crate) session: u32,
    slot: usize,
    pub(crate) token: CancellationToken,
    recording: StdMutex<Option<Recording>>,
    pub(crate) channel: Channel,
    /// How often the stream was opened again.
    pub(crate) opened: AtomicU32,
    /// The viewer skipped since then, so where to play is up to them.
    skipped: AtomicBool,
    /// When the credits start, and of which film or episode.
    credits: StdMutex<Option<(Option<i64>, f64)>>,
    #[cfg(debug_assertions)]
    asked: Instant,
    /// Whether these were printed: what is in it, and that there is a picture.
    #[cfg(debug_assertions)]
    told: [AtomicBool; 2],
}

impl Active {
    pub(crate) fn is_recording_from_memory(&self) -> bool {
        lock(&self.recording).as_ref().is_some_and(|x| x.watched.is_some())
    }
}

pub fn is_recording_to(path: &Path) -> bool {
    let active = lock(&ACTIVE).clone();
    active.iter().any(|a| lock(&a.recording).as_ref().is_some_and(|x| x.file() == path))
}

pub(crate) fn find(session: u32) -> Result<Arc<Active>> {
    lock(&ACTIVE)
        .iter()
        .find(|active| active.session == session)
        .cloned()
        .context(ENDED)
}

/// One of the mpv players.
#[derive(Clone)]
pub(crate) struct Player {
    app: AppHandle,
    label: &'static str,
}

impl Player {
    fn new(app: &AppHandle, active: &Active) -> Self {
        Self {
            app: app.clone(),
            label: SLOTS[active.slot],
        }
    }

    pub(crate) fn command(&self, name: &str, args: &[Value]) -> Result<()> {
        self.app
            .mpv()
            .command(name, &args.to_vec(), self.label)
            .map_err(|e| anyhow!("{e}"))
    }

    pub(crate) fn set(&self, name: &str, value: &str) -> Result<()> {
        self.app
            .mpv()
            .set_property(name, &json!(value), self.label)
            .map_err(|e| anyhow!("Failed to change {name}: {e}"))
    }

    /// Never use the "node" format: libmpv-wrapper 0.1.1 corrupts memory when asked for it.
    fn get(&self, name: &str, format: &str) -> Option<Value> {
        self.app
            .mpv()
            .get_property(name.to_string(), format.to_string(), self.label)
            .ok()
    }

    pub(crate) fn number(&self, name: &str) -> Option<f64> {
        self.get(name, "double")?.as_f64()
    }

    pub(crate) fn text(&self, name: &str) -> Option<String> {
        self.get(name, "string")?.as_str().map(str::to_string)
    }

    pub(crate) fn flag(&self, name: &str) -> Option<bool> {
        self.get(name, "flag")?.as_bool()
    }
}

/// Runs something on the player of a session, away from the threads that keep the app going.
pub(crate) async fn with_player<T: Send + 'static>(
    app: AppHandle,
    session: u32,
    work: impl FnOnce(&Player) -> Result<T> + Send + 'static,
) -> Result<T> {
    let active = find(session)?;
    let player = Player::new(&app, &active);
    tauri::async_runtime::spawn_blocking(move || work(&player))
        .await?
        // It closed in the meantime, so there was nothing left to change.
        .map_err(|e| if active.token.is_cancelled() { anyhow!(ENDED) } else { e })
}

#[derive(Debug, Clone)]
struct Recording {
    path: PathBuf,
    part: u32,
    size: u64,
    /// Seconds of video that had arrived when the file last grew and haven't been played yet.
    /// Below zero, something that arrived later is playing.
    unplayed: f64,
    /// The first and last moment watched while recording. None when it didn't start from memory.
    watched: Option<(f64, f64)>,
    /// The part that was last put on the list of recordings.
    listed: u32,
}

impl Recording {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            part: 1,
            size: 0,
            unplayed: 0.0,
            watched: None,
            listed: 0,
        }
    }

    /// Starts with the picture on screen. That arrived a while ago, so it comes from memory, and
    /// whatever arrives from now on is added to it. Not while a speaker gets the memory.
    fn start(player: &Player, path: PathBuf, from_memory: bool) -> Result<Self> {
        let file = path.to_string_lossy().to_string();
        if let Some((position, range)) = get_buffer(player).filter(|_| from_memory) {
            let from = position.max(range.start);
            // Without "async" this only returns once the recording ends.
            let args = [json!("dump-cache"), json!(from.to_string()), json!("no"), json!(file)];
            if player.command("async", &args).is_ok() && path.exists() {
                return Ok(Self {
                    watched: Some((from, from)),
                    ..Self::new(path)
                });
            }
            log::log("Failed to record from memory".to_string());
        }
        // Only has what arrives from now on.
        player.set("stream-record", &file)?;
        Ok(Self::new(path))
    }

    fn stop_writing(&self, player: &Player) -> Result<()> {
        // Otherwise it's a speaker that gets the memory.
        if self.watched.is_some() {
            // Fails when nothing is open anymore, and then nothing is being written either.
            _ = player.command("async", &[json!("dump-cache"), json!("0"), json!("no"), json!("")]);
        }
        player.set("stream-record", "")
    }

    /// Puts it on the list of recordings once there is a file.
    fn put_on_list(&mut self, player: &Player, channel: &Channel) {
        let file = self.file();
        if self.listed == self.part || !file.exists() {
            return;
        }
        self.listed = self.part;
        let image = channel.image.as_deref();
        if let Err(e) = crate::saved::add_recording(&file, &crate::edits::get_name(channel), false, image) {
            log::log(format!("Failed to put a recording on the list: {e:?}"));
        }
        _ = player.app.emit(crate::downloads::CHANGED_EVENT, ());
    }

    /// Call while recording, as rewinding shouldn't shorten the recording.
    fn watch(&mut self, position: f64) {
        if let Some((_, last)) = self.watched.as_mut() {
            *last = last.max(position);
        }
    }

    /// The part to keep, as the file also has what arrived but wasn't shown yet: seconds of a
    /// channel, and minutes of a movie. None when the start is no longer in memory.
    fn get_part_to_keep(&self, memory: &CacheRange) -> Option<(f64, f64)> {
        let (first, last) = self.watched?;
        let in_memory = first >= memory.start && last <= memory.end;
        (in_memory && last > first && memory.end - last > MIN_CUT_SECS).then_some((first, last))
    }

    /// Ends the recording with the picture on screen.
    fn finish(&mut self, player: &Player) -> Result<()> {
        let buffer = get_buffer(player);
        if let Some((position, _)) = &buffer {
            self.watch(*position);
        }
        let part = buffer.and_then(|(_, range)| self.get_part_to_keep(&range));
        self.stop_writing(player)?;
        // Written next to the full one, which stays if anything goes wrong.
        let Some((first, last)) = part else {
            return Ok(());
        };
        let extension = self.path.extension().unwrap_or_default().to_string_lossy();
        let cut = self.path.with_extension(format!("cut.{extension}"));
        let args = [json!(first.to_string()), json!(last.to_string()), json!(cut.to_string_lossy())];
        let written = player.command("dump-cache", &args).is_ok()
            && std::fs::metadata(&cut).is_ok_and(|file| file.len() > 0);
        self.wait_until_saved()?;
        if !written || is_in_use(&cut) || std::fs::rename(&cut, self.file()).is_err() {
            _ = std::fs::remove_file(&cut);
            log::log("Failed to cut the end off the recording".to_string());
        }
        Ok(())
    }

    /// mpv stops writing when a channel starts its clock again from zero, until the clock has
    /// caught up. The time since the file grew says nothing, as some providers send the stream
    /// in bursts 10 seconds apart. What plays without having been recorded does.
    /// A file that never got going isn't stalled: another one wouldn't help.
    fn has_stalled(&mut self, size: u64, buffered: f64, played: f64) -> bool {
        if size != self.size {
            self.size = size;
            self.unplayed = buffered;
        }
        self.unplayed -= played;
        size > 0 && self.unplayed < -STALLED_SECONDS
    }

    /// Carries on in a new file, as mpv would overwrite the old one.
    fn start_next_part(&mut self, player: &Player) -> Result<()> {
        // Attempts that never got going leave no file, so their name can be used again.
        while self.file().exists() {
            self.part += 1;
        }
        let stopped = self.stop_writing(player);
        *self = Self {
            part: self.part,
            ..Self::new(self.path.clone())
        };
        stopped?;
        player.set("stream-record", &self.file().to_string_lossy())
    }

    /// mpv finishes the file in its own time, and until then it can't be played.
    fn wait_until_saved(&self) -> Result<()> {
        let started = Instant::now();
        while self.file().exists() && is_in_use(&self.file()) {
            if started.elapsed() > SAVE_TIMEOUT {
                bail!("The recording isn't finished yet. Close the channel to finish it");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if !self.file().exists() {
            bail!("That was too short: nothing had been recorded yet");
        }
        Ok(())
    }

    fn file(&self) -> PathBuf {
        if self.part == 1 {
            return self.path.clone();
        }
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let extension = self.path.extension().unwrap_or_default().to_string_lossy();
        self.path
            .with_file_name(format!("{stem} (part {}).{extension}", self.part))
    }
}

#[cfg(target_os = "macos")]
use crate::mac_system::is_open as is_in_use;

#[cfg(not(target_os = "macos"))]
fn is_in_use(file: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // Asking for the file without sharing it only works once nothing else has it open.
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(file)
        .is_err()
}

fn lock<T>(mutex: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlayRequest {
    /// Chosen by the page and sent back with every event, so it can ignore old ones.
    session: u32,
    /// The sessions that keep playing next to this one. Any other is stopped.
    alongside: Vec<u32>,
    area: Area,
    initial: Vec<PlayerSetting>,
    record: bool,
    record_path: Option<String>,
    safe_mode: bool,
    /// Not where it was left the last time.
    from_start: bool,
    /// It's opened to be trimmed, which says nothing about how far it was watched.
    trimming: bool,
}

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
    Shape(Shape),
    Brightness(f64),
    Contrast(f64),
    Saturation(f64),
    Deinterlace(bool),
    /// Seconds that the sound is later than the picture.
    AudioDelay(f64),
    Speed(f64),
    SubtitleSize(f64),
    /// From 0 at the bottom to 100 at the top.
    SubtitleHeight(f64),
    SubtitleColour(SubtitleColour),
    SubtitleBackground(SubtitleBackground),
    SubtitleDelay(f64),
}

/// The colours match those in subtitle-options.component.ts
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleColour {
    White,
    Yellow,
    Green,
    Blue,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleBackground {
    None,
    Shade,
    Black,
}

/// How the picture fits its part of the window.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Original,
    /// Cuts off the edges.
    Fill,
    Stretch,
}

impl PlayerSetting {
    fn to_properties(&self) -> Vec<(&'static str, String)> {
        let yes_no = |on: bool| if on { "yes" } else { "no" }.to_string();
        let level = |value: f64| value.clamp(-100.0, 100.0).to_string();
        let property = match self {
            Self::Shape(shape) => {
                let (keep_shape, cut) = match shape {
                    Shape::Original => (true, "0"),
                    Shape::Fill => (true, "1"),
                    Shape::Stretch => (false, "0"),
                };
                return vec![("keepaspect", yes_no(keep_shape)), ("panscan", cut.into())];
            }
            Self::Brightness(value) => ("brightness", level(*value)),
            Self::Contrast(value) => ("contrast", level(*value)),
            Self::Saturation(value) => ("saturation", level(*value)),
            // Only touches what the stream says is interlaced.
            Self::Deinterlace(on) => ("deinterlace", if *on { "auto" } else { "no" }.into()),
            Self::AudioDelay(seconds) => ("audio-delay", seconds.clamp(-10.0, 10.0).to_string()),
            Self::Speed(speed) => ("speed", speed.clamp(0.25, 4.0).to_string()),
            Self::SubtitleSize(scale) => ("sub-scale", scale.clamp(0.25, 4.0).to_string()),
            // Not all the way up, where they would leave the screen.
            Self::SubtitleHeight(height) => ("sub-pos", (100.0 - height.clamp(0.0, 100.0) * 0.88).round().to_string()),
            Self::SubtitleColour(colour) => {
                let colour = match colour {
                    SubtitleColour::White => WHITE,
                    SubtitleColour::Yellow => "#FFFFE04A",
                    SubtitleColour::Green => "#FF7DF58F",
                    SubtitleColour::Blue => "#FF7FDCFF",
                };
                ("sub-color", colour.into())
            }
            Self::SubtitleBackground(background) => {
                let (style, colour) = match background {
                    SubtitleBackground::None => (NO_BOX, "#00000000"),
                    SubtitleBackground::Shade => ("background-box", "#99000000"),
                    SubtitleBackground::Black => ("background-box", "#FF000000"),
                };
                return vec![("sub-back-color", colour.into()), ("sub-border-style", style.into())];
            }
            Self::SubtitleDelay(seconds) => ("sub-delay", seconds.clamp(-60.0, 60.0).to_string()),
            Self::Pause(on) => ("pause", yes_no(*on)),
            Self::Volume(volume) => ("volume", volume.clamp(0.0, 100.0).to_string()),
            Self::Mute(on) => ("mute", yes_no(*on)),
            Self::Audio(id) => ("aid", id.to_string()),
            Self::Subtitle(id) => ("sid", id.map_or("no".to_string(), |id| id.to_string())),
        };
        vec![property]
    }

    fn apply(&self, player: &Player) -> Result<()> {
        self.to_properties()
            .iter()
            .try_for_each(|(name, value)| player.set(name, value))?;
        if matches!(self, Self::SubtitleColour(_) | Self::SubtitleBackground(_)) {
            // Some subtitles come with a style of their own, which stays until the viewer picks another.
            let own = player.text("sub-color").as_deref() == Some(WHITE)
                && player.text("sub-border-style").as_deref() == Some(NO_BOX);
            player.set("sub-ass-override", if own { "scale" } else { "force" })?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct PlayerState {
    session: u32,
    ready: bool,
    live: bool,
    buffering: bool,
    /// The stream dropped out and is being tried again.
    reconnecting: bool,
    /// The file being recorded to.
    recording: Option<String>,
    /// Place in the list of episodes, counted from 0.
    episode: i64,
    episodes: i64,
    /// Whole seconds. Only for movies, which have a timeline.
    position: i64,
    duration: i64,
    seekable: bool,
    paused: bool,
    volume: f64,
    tracks: Vec<Track>,
    /// Whole seconds that can be rewound, and that playback is behind the newest video.
    rewindable: i64,
    behind: i64,
    /// Where the newest video of a live stream is, on the stream's own clock.
    received: Option<f64>,
    /// Where it went on from the last time, in whole seconds. 0 when it started from the beginning.
    resumed: i64,
    /// Enough of this film or episode was watched to count. Never for live channels.
    started: bool,
}

#[derive(Debug, Default, Deserialize)]
struct CacheState {
    #[serde(default, rename = "seekable-ranges")]
    ranges: Vec<CacheRange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(crate) struct CacheRange {
    pub(crate) start: f64,
    pub(crate) end: f64,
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
    #[serde(skip_serializing)]
    codec: Option<String>,
}

pub async fn set(app: AppHandle, session: u32, setting: PlayerSetting) -> Result<()> {
    if speaker::is_casting(session) {
        match setting {
            // The picture waits for the speaker.
            PlayerSetting::Pause(on) => {
                speaker::tell(session, speaker::Command::Pause(on));
                return Ok(());
            }
            // These keep the picture in step with the speaker, and this PC silent.
            PlayerSetting::Speed(_) | PlayerSetting::Mute(_) => return Ok(()),
            _ => {}
        }
    }
    with_player(app, session, move |player| setting.apply(player)).await
}

/// What the stream really is. Anything unknown is left empty.
#[derive(Debug, Serialize)]
pub struct StreamDetails {
    width: Option<i64>,
    height: Option<i64>,
    fps: Option<f64>,
    interlaced: Option<bool>,
    gamma: Option<String>,
    /// What the brightness is turned into for the screen.
    screen_gamma: Option<String>,
    pixels: Option<String>,
    video_codec: Option<String>,
    /// Bits per second.
    video_bitrate: Option<f64>,
    audio_codec: Option<String>,
    audio_bitrate: Option<f64>,
    channels: Option<i64>,
    sample_rate: Option<i64>,
    /// Bytes per second.
    download_speed: Option<f64>,
    /// Seconds.
    buffer: Option<f64>,
    decoder: Option<String>,
    dropped: i64,
}

pub async fn get_details(app: AppHandle, session: u32) -> Result<StreamDetails> {
    with_player(app, session, |player| {
        let whole = |name: &str| player.number(name).map(|value| value as i64);
        Ok(StreamDetails {
            width: whole("video-params/w"),
            height: whole("video-params/h"),
            fps: player
                .number("container-fps")
                .or_else(|| player.number("estimated-vf-fps")),
            interlaced: player.flag("video-frame-info/interlaced"),
            gamma: player.text("video-params/gamma"),
            screen_gamma: player.text("video-target-params/gamma"),
            // With hardware decoding, the second is only the name of the decoder.
            pixels: player
                .text("video-params/hw-pixelformat")
                .or_else(|| player.text("video-params/pixelformat")),
            video_codec: player.text("video-format"),
            video_bitrate: player.number("video-bitrate"),
            audio_codec: player.text("audio-codec-name"),
            audio_bitrate: player.number("audio-bitrate"),
            channels: whole("audio-params/channel-count"),
            sample_rate: whole("audio-params/samplerate"),
            download_speed: player.number("cache-speed"),
            buffer: player.number("demuxer-cache-duration"),
            decoder: player.text("hwdec-current"),
            dropped: whole("frame-drop-count").unwrap_or_default()
                + whole("decoder-frame-drop-count").unwrap_or_default(),
        })
    })
    .await
}

/// The parts that the file itself says it has.
pub async fn get_chapters(app: AppHandle, session: u32) -> Result<Vec<crate::skips::Chapter>> {
    with_player(app, session, |player| {
        // As text, because the "node" format can't be used.
        Ok(player.text("chapter-list").and_then(|x| serde_json::from_str(&x).ok()).unwrap_or_default())
    })
    .await
}

/// So it counts as finished from there on.
pub fn set_credits(session: u32, id: Option<i64>, credits: Option<f64>) {
    // It may have been closed in the meantime.
    if let Ok(active) = find(session) {
        *lock(&active.credits) = credits.map(|x| (id, x));
    }
}

/// Moves and resizes the videos.
pub async fn place(app: AppHandle, areas: Vec<(u32, Area)>) -> Result<()> {
    let areas = areas
        .into_iter()
        // One may have ended in the meantime.
        .filter_map(|(session, area)| Some((SLOTS[find(session).ok()?.slot], area)))
        .collect();
    tauri::async_runtime::spawn_blocking(move || video_area::place(&app, areas)).await?
}

pub fn stop(session: u32) {
    if let Ok(active) = find(session) {
        active.token.cancel();
    }
}

pub fn is_playing() -> bool {
    !lock(&ACTIVE).is_empty()
}

/// Resolves when every video has closed and its recording is saved.
pub async fn stop_all() {
    lock(&ACTIVE).iter().for_each(|a| a.token.cancel());
    let closed = async {
        for turn in &TURNS {
            drop(turn.lock().await);
        }
        speaker::wait_until_stopped().await;
    };
    if tokio::time::timeout(STOP_TIMEOUT, closed).await.is_err() {
        log::log("A video took too long to close".to_string());
    }
}

pub async fn next_episode(app: AppHandle, session: u32) -> Result<()> {
    with_player(app, session, |player| {
        // Where the last one went on has nothing to do with this one.
        player.set("start", "none")?;
        player.command("playlist-next", &[])
    })
    .await
}

/// Starts or stops recording what is playing. Returns where a new recording goes.
pub async fn record(
    app: AppHandle,
    session: u32,
    on: bool,
    path: Option<String>,
) -> Result<Option<String>> {
    let active = find(session)?;
    with_player(app, session, move |player| {
        if on {
            let path = PathBuf::from(mpv::get_record_path(path)?);
            let mut recording = lock(&active.recording);
            let started = path.to_string_lossy().to_string();
            *recording = Some(Recording::start(player, path, !speaker::is_casting(session))?);
            return Ok(Some(started));
        }
        // Not locked while waiting, as that would freeze the player.
        let finished = lock(&active.recording).take();
        if let Some(mut finished) = finished {
            finished.finish(player)?;
            finished.wait_until_saved()?;
            finished.put_on_list(player, &active.channel);
            #[cfg(target_os = "macos")]
            crate::mac_quicktime::fix_recordings();
            _ = player.app.emit(crate::downloads::CHANGED_EVENT, ());
        }
        Ok(None)
    })
    .await
}

/// Skips within the video that is still in memory. Negative goes back.
/// Movies that the server can jump around in skip freely.
pub async fn skip(app: AppHandle, session: u32, seconds: f64, live: bool) -> Result<()> {
    let active = find(session)?;
    active.skipped.store(true, Ordering::Relaxed);
    with_player(app, session, move |player| {
        if !live && is_fully_seekable(player) {
            return seek(player, seconds, "relative+exact");
        }
        let Some((position, range)) = get_buffer(player) else {
            return Ok(());
        };
        let target = range.target(position, seconds);
        if let Some(recording) = lock(&active.recording).as_mut() {
            recording.unplayed -= target - position;
        }
        seek(player, target, "absolute+exact")
    })
    .await
}

/// A live stream that just opened, of which most of the stored video is skipped first.
#[derive(Clone, Copy)]
struct Opening {
    /// Paused until then, so none of the older video is seen or heard.
    held: bool,
    since: Option<Instant>,
    received: f64,
    /// When something last arrived.
    grew: Instant,
    /// Set once it plays: since when it does, and how much had arrived at the last look.
    rest: Option<Rest>,
}

#[derive(Clone, Copy)]
struct Rest {
    since: Instant,
    looked: Instant,
    received: f64,
}

impl Opening {
    fn new(held: bool) -> Self {
        Self {
            held,
            since: None,
            received: f64::INFINITY,
            grew: Instant::now(),
            rest: None,
        }
    }

    /// Call while there is a picture. None once playback is where it should start.
    fn skip(mut self, player: &Player, active: &Active) -> Option<Self> {
        // A recording would miss what is skipped.
        if lock(&active.recording).is_some() {
            return self.finish(player);
        }
        if let Some(rest) = self.rest {
            return self.skip_rest(player, active, rest);
        }
        let waited = self.since.get_or_insert_with(Instant::now).elapsed();
        let Some((position, range)) = get_buffer(player) else {
            return if waited > WAIT_FOR_STORED { self.begin(player, active, None) } else { Some(self) };
        };
        if self.received.is_infinite() || range.end > self.received + 0.1 {
            self.received = range.end;
            self.grew = Instant::now();
        }
        let still_coming = self.grew.elapsed() < STORED_PAUSE;
        #[cfg(debug_assertions)]
        print_timing(active, &format!("has {:.1} s stored, at {position:.1}", range.end - range.start));
        let target = range.end - CLOSE_TO_LIVE_SECS;
        if target - position >= MIN_START_SKIP_SECS {
            // Out of the buffer or not possible: then it starts where it is.
            return match seek(player, target, "absolute+exact") {
                Ok(()) => Some(self),
                Err(_) => self.finish(player),
            };
        }
        let enough = target >= position - 1.0;
        if waited > WAIT_FOR_STORED || (enough && !still_coming) {
            return self.begin(player, active, Some(range.end));
        }
        Some(self)
    }

    /// Plays from here. Whatever else is stored is skipped once it's all in.
    fn begin(mut self, player: &Player, #[cfg_attr(not(debug_assertions), allow(unused))] active: &Active, received: Option<f64>) -> Option<Self> {
        self.finish(player);
        #[cfg(debug_assertions)]
        print_timing(active, "plays");
        #[cfg(debug_assertions)]
        println!("[embedded timing] {:.1} s stored ahead", received.unwrap_or(f64::NAN) - player.number("time-pos").unwrap_or(f64::NAN));
        self.held = false;
        let now = Instant::now();
        self.rest = Some(Rest { since: now, looked: now, received: received.unwrap_or(f64::NEG_INFINITY) });
        Some(self)
    }

    fn skip_rest(mut self, player: &Player, active: &Active, rest: Rest) -> Option<Self> {
        if active.skipped.load(Ordering::Relaxed) || speaker::is_casting(active.session) || player.flag("pause") == Some(true) {
            return None;
        }
        let looked = rest.looked.elapsed();
        if looked < STORED_IS_IN_AFTER {
            return Some(self);
        }
        let Some((position, range)) = get_buffer(player) else {
            return (rest.since.elapsed() < WAIT_FOR_REST).then_some(self);
        };
        if range.end - rest.received > looked.as_secs_f64() * HARDLY_MORE && rest.since.elapsed() < WAIT_FOR_REST {
            self.rest = Some(Rest { looked: Instant::now(), received: range.end, ..rest });
            return Some(self);
        }
        let target = range.end - CLOSE_TO_LIVE_SECS;
        if target - position >= MIN_START_SKIP_SECS {
            #[cfg(debug_assertions)]
            println!("[embedded timing] skips {:.1} s that came later", target - position);
            // Not possible: then it goes on from where it is.
            _ = seek(player, target, "absolute+exact");
        }
        None
    }

    fn finish(self, player: &Player) -> Option<Self> {
        if self.held && player.set("pause", "no").is_err() {
            log::log("Failed to start playing".to_string());
        }
        None
    }
}

/// Jumps to a place in a movie.
pub async fn seek_to(app: AppHandle, session: u32, seconds: f64) -> Result<()> {
    with_player(app, session, move |player| seek(player, seconds, "absolute")).await
}

/// Goes to the last moment up to there where the video can be cut without converting it, and says when that is.
pub async fn find_cut(app: AppHandle, session: u32, seconds: f64) -> Result<f64> {
    with_player(app, session, move |player| {
        player.set("pause", "yes")?;
        seek(player, seconds, "absolute+keyframes")?;
        let since = Instant::now();
        loop {
            std::thread::sleep(FIND_CUT_EVERY);
            if player.flag("seeking") == Some(false)
                && let Some(position) = player.number("time-pos")
            {
                return Ok(position.max(0.0));
            }
            if since.elapsed() > FIND_CUT_FOR {
                bail!("This moment can't be shown");
            }
        }
    })
    .await
}

pub(crate) fn seek(player: &Player, target: f64, mode: &str) -> Result<()> {
    player
        .command("seek", &[json!(target), json!(mode)])
        .map_err(|e| anyhow!("Failed to skip: {e}"))
}

/// False when only the part in memory can be reached.
fn is_fully_seekable(player: &Player) -> bool {
    player.flag("seekable") == Some(true) && player.flag("partially-seekable") != Some(true)
}

/// The current position and the stretch of buffered video around it.
pub(crate) fn get_buffer(player: &Player) -> Option<(f64, CacheRange)> {
    let position = player.number("time-pos")?;
    let cache: CacheState =
        serde_json::from_str(&player.text("demuxer-cache-state")?).ok()?;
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
    request: PlayRequest,
    state: State<'_, Mutex<AppState>>,
) -> Result<()> {
    let (active, stopped) = {
        let mut all = lock(&ACTIVE);
        let (kept, stopped): (Vec<_>, Vec<_>) = all
            .iter()
            .cloned()
            .partition(|a| request.alongside.contains(&a.session) && !a.token.is_cancelled());
        stopped.iter().for_each(|a| a.token.cancel());
        let active = Arc::new(Active {
            session: request.session,
            slot: (0..SLOTS.len()).find(|slot| kept.iter().all(|a| a.slot != *slot)).context("There is no room for another video")?,
            token: CancellationToken::new(),
            recording: StdMutex::new(None),
            channel: channel.clone(),
            opened: AtomicU32::new(0),
            skipped: AtomicBool::new(false),
            credits: StdMutex::new(None),
            #[cfg(debug_assertions)]
            asked: Instant::now(),
            #[cfg(debug_assertions)]
            told: Default::default(),
        });
        all.push(active.clone());
        (active, stopped)
    };
    // They have to be gone, as they may be using the only allowed stream.
    while lock(&ACTIVE).iter().any(|a| stopped.iter().any(|x| Arc::ptr_eq(a, x))) {
        tokio::time::sleep(CHECK_CLOSED_EVERY).await;
    }
    let _turn = TURNS[active.slot].lock().await;
    #[cfg(debug_assertions)]
    print_timing(&active, "may start");
    let result = if active.token.is_cancelled() {
        Ok(())
    } else {
        play_in_turn(&app, channel, request, &active, state).await
    };
    lock(&ACTIVE).retain(|a| !Arc::ptr_eq(a, &active));
    // It may have ended with a recording.
    #[cfg(target_os = "macos")]
    tauri::async_runtime::spawn_blocking(crate::mac_quicktime::fix_recordings);
    result
}

async fn play_in_turn(
    app: &AppHandle,
    channel: Channel,
    request: PlayRequest,
    active: &Arc<Active>,
    state: State<'_, Mutex<AppState>>,
) -> Result<()> {
    let source = channel
        .source_id
        .and_then(|id| sql::get_source_from_id(id).ok());
    let limit = source.as_ref().and_then(|s| s.max_streams);
    let same_source = lock(&ACTIVE)
        .iter()
        .filter(|a| request.alongside.contains(&a.session) && channel.source_id.is_some() && a.channel.source_id == channel.source_id)
        .count();
    if let Some(limit) = limit.filter(|limit| same_source > 0 && same_source >= usize::from(*limit)) {
        bail!(
            "Your provider allows {limit} stream{} at a time",
            if limit == 1 { "" } else { "s" }
        );
    }
    if let Some(source) = &source {
        utils::check_room(source, !request.alongside.is_empty(), &state).await?;
    }
    let live = channel.media_type == media_type::LIVESTREAM;
    let route = vpn::watch_changes();
    let args = mpv::get_play_args(&channel, false, None, request.safe_mode, &source)?;
    let (mut options, urls) = split_args(args);
    // Reconnecting and remembering the place in a movie are handled here instead.
    options.retain(|(name, _)| name != "loop-playlist" && name != "save-position-on-quit");
    if request.record {
        let path = PathBuf::from(mpv::get_record_path(request.record_path)?);
        options.push(("stream-record".into(), path.to_string_lossy().to_string()));
        *lock(&active.recording) = Some(Recording::new(path));
    }
    let (from_start, trimming) = (request.from_start, request.trimming);
    let mut items = Vec::new();
    if !live && !trimming {
        let mut channels = vec![channel.clone()];
        if channel.episode_num.is_some() {
            // The same ones as in `get_play_args`.
            channels.extend(sql::find_all_episodes_after(&channel)?);
        }
        let keys = progress::get_keys(&channels)?;
        items = channels.into_iter().zip(keys).map(|(channel, key)| Item { id: channel.id, key }).collect();
    }
    let first = items.first().and_then(|x| x.key.as_ref()).filter(|_| !from_start);
    let resume_at = first.map(progress::get_start).transpose()?.flatten();
    let stream = Stream {
        live,
        start_close_to_live: live && !request.record && crate::settings::get_settings()?.start_close_to_live.unwrap_or(true),
        items,
        start: resume_at,
        // From before the app remembered this itself.
        old_places: !live && !trimming && !from_start && resume_at.is_none() && channel.episode_num.is_none(),
        options,
        urls,
        many: request.alongside.len() + 1 >= MANY,
        initial: request.initial,
        area: request.area,
        route,
    };
    let key = format!("embedded-{}", active.session);
    let source_id = source.as_ref().and_then(|s| s.id);

    if let Some(source) = source.as_ref().filter(|_| request.alongside.is_empty()) {
        _ = utils::close_oldest(source, &state)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    if let Some(source_id) = source_id {
        _ = utils::insert_play_token(source_id, key.clone(), active.token.clone(), &state)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }

    if let Some(source) = source.as_ref() {
        utils::pause_downloads(source, &state).await;
    }

    let player = Player::new(app, active);
    let result = run(&player, stream, active).await;
    // Also when it ended by itself: from here on it can't be changed anymore.
    active.token.cancel();

    let closed = tauri::async_runtime::spawn_blocking(move || {
        #[cfg(debug_assertions)]
        let started = Instant::now();
        let destroyed = player.app.mpv().destroy(player.label);
        #[cfg(debug_assertions)]
        {
            println!("[embedded timing] shut down in {} ms", started.elapsed().as_millis());
            report_problems(player.label);
        }
        destroyed?;
        video_area::destroy(&player.app, player.label)
    })
    .await;
    if let Ok(Err(e)) = closed {
        log::log(format!("Failed to close embedded player: {e}"));
    }
    if let Some(source_id) = source_id {
        _ = utils::remove_from_play_stop(state, &source_id, &key)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    result
}

/// A film, or one of several episodes.
struct Item {
    id: Option<i64>,
    key: Option<progress::Key>,
}

/// How far one of them is, in seconds.
#[derive(Clone, Copy)]
struct Place {
    item: usize,
    position: f64,
    duration: f64,
}

struct Stream {
    live: bool,
    start_close_to_live: bool,
    /// What plays, one after the other. Empty when it isn't remembered how far it was watched.
    items: Vec<Item>,
    /// Where the first one goes on, in seconds.
    start: Option<f64>,
    /// mpv may still know where it was left.
    old_places: bool,
    options: Vec<(String, String)>,
    urls: Vec<String>,
    /// Several play already.
    many: bool,
    initial: Vec<PlayerSetting>,
    area: Area,
    /// Tells when the VPN is turned on or off.
    route: watch::Receiver<u64>,
}

/// How mpv makes the picture fit its place, from before it was simplified for Multiview.
///
/// The usual way reads a 4K picture many times over. On a GeForce GT 1030, two of those and two in Full HD then lose hundreds of frames.
/// This way each loses 0 to 4, and in a square of the window the difference can hardly be seen.
struct Drawing(Vec<(&'static str, String)>);

impl Drawing {
    const SIMPLE: [(&'static str, &'static str); 6] = [
        ("scale", "bilinear"),
        ("dscale", "bilinear"),
        ("cscale", "bilinear"),
        ("correct-downscaling", "no"),
        ("linear-downscaling", "no"),
        ("sigmoid-upscaling", "no"),
    ];

    fn simplify(player: &Player) -> Self {
        let before = Self::SIMPLE.iter().filter_map(|(name, _)| Some((*name, player.text(name)?))).collect();
        for (name, value) in Self::SIMPLE {
            _ = player.set(name, value);
        }
        Self(before)
    }

    fn restore(self, player: &Player) -> Option<Self> {
        for (name, value) in self.0 {
            _ = player.set(name, &value);
        }
        None
    }
}

async fn run(player: &Player, stream: Stream, active: &Arc<Active>) -> Result<()> {
    let stream = Arc::new(stream);
    let (player_clone, stream_clone) = (player.clone(), stream.clone());
    tauri::async_runtime::spawn_blocking(move || start(&player_clone, &stream_clone)).await??;
    #[cfg(debug_assertions)]
    print_timing(active, "asked for the stream");

    let mut simple: Option<Drawing> = None;
    let mut started = Instant::now();
    let mut checked_vpn = false;
    let mut ready = false;
    let mut idle_polls = 0;
    let mut last_state = None;
    let mut lost_at: Option<Instant> = None;
    let mut last_attempt = Instant::now();
    let mut opening = stream.start_close_to_live.then(|| Opening::new(true));
    let mut route = stream.route.clone();
    let mut captions: Option<Captions> = None;
    // Where to start is only meant for the first one, so it's taken back after a while.
    let mut rerouted: Option<Instant> = stream.start.map(|_| Instant::now());
    let mut place: Option<Place> = None;
    let mut saved = Instant::now();
    let mut changed_episode: Option<Instant> = None;
    // How long this film or episode has played, without pauses.
    let mut watched = Duration::ZERO;
    let mut last_poll = Instant::now();
    #[cfg(debug_assertions)]
    let mut polls = 0;
    loop {
        tokio::select! {
            _ = active.token.cancelled() => {
                save_place(player, &stream, active, place, watched).await;
                return Ok(());
            }
            _ = route.changed() => {
                idle_polls = 0;
                rerouted = Some(Instant::now());
                // One that didn't start yet still has to.
                let held = opening.is_some_and(|x| x.held);
                opening = stream.start_close_to_live.then(|| Opening::new(held));
                active.skipped.store(false, Ordering::Relaxed);
                let (player, active, stream) = (player.clone(), active.clone(), stream.clone());
                tauri::async_runtime::spawn_blocking(move || reroute(&player, &active, &stream)).await??;
                continue;
            }
            _ = tokio::time::sleep(if ready && last_state.is_some() { POLL } else { POLL_OPENING }) => {}
        }
        let (player_clone, active_clone, live) = (player.clone(), active.clone(), stream.live);
        let snapshot = tauri::async_runtime::spawn_blocking(move || {
            keep_recording(&player_clone, &active_clone);
            let mut snapshot = get_snapshot(&player_clone, &active_clone, live, ready)?;
            let has_picture = snapshot.playing && snapshot.state.ready;
            #[cfg(debug_assertions)]
            if !snapshot.state.tracks.is_empty() && !active_clone.told[0].swap(true, Ordering::Relaxed) {
                print_timing(&active_clone, "knows what is in it");
            }
            #[cfg(debug_assertions)]
            if has_picture && !active_clone.told[1].swap(true, Ordering::Relaxed) {
                print_timing(&active_clone, "has a picture");
                if let Some((position, range)) = get_buffer(&player_clone) {
                    println!("[embedded timing] stored {:.1} s, at {:.1}", range.end - range.start, position - range.start);
                }
            }
            let still_opening = match opening {
                Some(opening) if has_picture => opening.skip(&player_clone, &active_clone),
                other => other,
            };
            if opening.is_some_and(|opening| opening.held) {
                // The page shows the picture once it's the right one.
                snapshot.state.ready &= still_opening.is_none();
                snapshot.state.paused = false;
            }
            let captions = Captions::is_needed(&snapshot.state.tracks)
                .then(|| captions.unwrap_or_else(|| Captions::start(&player_clone)));
            Some((snapshot, still_opening, captions))
        })
        .await?;
        // The player is gone, for example because the window was closed.
        let Some((Snapshot { idle, playing, mut state }, still_opening, new_captions)) = snapshot else {
            return Ok(());
        };
        opening = still_opening;
        captions = new_captions;
        if (lock(&ACTIVE).len() > 1) != simple.is_some() {
            let (player, before) = (player.clone(), simple.take());
            simple = tauri::async_runtime::spawn_blocking(move || match before {
                Some(before) => before.restore(&player),
                None => Some(Drawing::simplify(&player)),
            })
            .await?;
        }
        state.resumed = stream.start.unwrap_or_default() as i64;

        let item = state.episode as usize;
        if let Some(last) = place.filter(|x| playing && x.item != item) {
            save_place(player, &stream, active, Some(last), watched).await;
            place = None;
            watched = Duration::ZERO;
            changed_episode = Some(Instant::now());
        }
        // Not all of the time that the PC was asleep.
        let passed = last_poll.elapsed().min(Duration::from_secs(1));
        last_poll = Instant::now();
        if playing && state.ready && !state.paused && !state.buffering && !stream.live {
            watched += passed;
        }
        state.started = watched >= STARTED_AFTER;
        if playing && state.duration > 0 && changed_episode.is_none_or(|x| x.elapsed() > SETTLE_EPISODE) {
            place = Some(Place { item, position: state.position as f64, duration: state.duration as f64 });
            if saved.elapsed() > SAVE_PLACE_EVERY && !state.paused {
                saved = Instant::now();
                save_place(player, &stream, active, place, watched).await;
            }
        }

        ready = state.ready;
        if last_state.as_ref() != Some(&state) {
            player.app.emit_to(WINDOW, STATE_EVENT, &state)?;
            last_state = Some(state);
        }
        if !ready && !checked_vpn && started.elapsed() > NOTHING_AFTER {
            checked_vpn = true;
            let player = player.clone();
            if tauri::async_runtime::spawn_blocking(move || renew_vpn(&player)).await? {
                // `route` tells that it can go on.
                started = Instant::now();
            }
        }
        if !ready && started.elapsed() > OPEN_TIMEOUT {
            bail!("The stream did not start within 30 seconds");
        }
        if playing {
            lost_at = None;
            if rerouted.take_if(|at| at.elapsed() > REROUTE_TIME).is_some() {
                // Only meant for the video that was playing.
                _ = player.set("start", "none");
            }
        }
        if lost_at.is_some_and(|at| at.elapsed() > RECONNECT_FOR) {
            bail!("The channel stopped and could not be reached again");
        }
        idle_polls = if idle { idle_polls + 1 } else { 0 };
        if idle_polls >= IDLE_POLLS_BEFORE_END {
            if !ready {
                bail!("The stream could not be opened");
            }
            if !stream.live {
                save_place(player, &stream, active, place, watched).await;
                if !vpn::is_ready() {
                    bail!("The VPN isn't connected, so the video stopped");
                }
                return Ok(());
            }
            let first_attempt = lost_at.is_none();
            lost_at.get_or_insert_with(Instant::now);
            if first_attempt || last_attempt.elapsed() >= RECONNECT_EVERY {
                last_attempt = Instant::now();
                idle_polls = 0;
                // The viewer may have paused it, so that is left alone here.
                opening = stream.start_close_to_live.then(|| Opening::new(false));
                active.skipped.store(false, Ordering::Relaxed);
                let (player_clone, active_clone) = (player.clone(), active.clone());
                let stream_clone = stream.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    reconnect(&player_clone, &active_clone, &stream_clone.urls)
                })
                .await??;
            }
        }
        #[cfg(debug_assertions)]
        {
            polls += 1;
            if polls % POLLS_PER_STATS == 0 {
                let player = player.clone();
                _ = tauri::async_runtime::spawn_blocking(move || print_stats(&player)).await;
            }
        }
    }
}

/// Since the click.
#[cfg(debug_assertions)]
fn print_timing(active: &Active, what: &str) {
    println!("[embedded timing] {} {what} after {} ms", active.session, active.asked.elapsed().as_millis());
}

/// How mpv shows subtitles normally.
const WHITE: &str = "#FFFFFFFF";
const NO_BOX: &str = "outline-and-shadow";
/// What mpv calls closed captions.
const CAPTIONS: &str = "eia_608";
const CAPTIONS_POLL: Duration = Duration::from_millis(50);
const CAPTIONS_POLLS_PER_LOOK: u32 = 5;
/// Any number will do.
const CAPTIONS_OVERLAY: &str = "608";

/// For a live stream, in MiB. The second is larger: after rewinding, all of the first is ahead of the viewer again, and mpv
/// stops reading the stream once it's full.
fn get_buffers(memory: u64) -> (u64, u64) {
    let behind = ((memory >> 20) / REWIND_SHARE).clamp(MIN_REWIND_BUFFER, REWIND_BUFFER);
    (behind, behind * 4 / 3)
}

fn start(player: &Player, stream: &Stream) -> Result<()> {
    let window = video_area::create(&player.app, player.label, stream.area)?;
    // Only options every libmpv build knows: one unknown option here stops mpv from starting.
    let mut config: MpvConfig = serde_json::from_value(json!({
        "initialOptions": {
            "vo": "gpu-next",
            "keepaspect": "yes",
            "osc": "no",
            // A black window from the start, so the desktop never shows through the page.
            "force-window": "yes",
            "input-default-bindings": "no",
            "input-vo-keyboard": "no",
            "network-timeout": "20",
        }
    }))?;
    config
        .initial_options
        .insert("wid".to_string(), json!(window));
    let mut add = |name: &str, value: &str| {
        config
            .initial_options
            .insert(name.to_string(), json!(value));
    };
    if stream.live {
        let (behind, ahead) = get_buffers(utils::get_memory() / if stream.many { 4 } else { 1 });
        add("demuxer-max-back-bytes", &format!("{behind}MiB"));
        add("demuxer-max-bytes", &format!("{ahead}MiB"));
        add("demuxer-donate-buffer", "no");
    }
    if stream.old_places {
        let dir = app_dirs::project_dirs()?.data_dir().join("watch_later");
        std::fs::create_dir_all(&dir)?;
        add("watch-later-dir", &dir.to_string_lossy());
        add("watch-later-options", "start");
    }
    #[cfg(debug_assertions)]
    if let Some(path) = debug_log_path(player.label) {
        add("log-file", &path.to_string_lossy());
    }
    player
        .app
        .mpv()
        .init(config, player.label)
        .map_err(|e| anyhow!("Failed to start the embedded player: {e}"))?;

    // get_play_args only turns curl off when the separately installed mpv has it.
    let curl_off = ("curl-enabled".to_string(), "no".to_string());
    for (name, value) in std::iter::once(&curl_off).chain(&stream.options) {
        let result = if name == "profile" {
            player.command("apply-profile", &[json!(value)])
        } else if name == "hwdec" && value == "auto" {
            player.set(name, HARDWARE_DECODING)
        } else {
            player.set(name, value)
        };
        // Values can hold private headers, so only the name is logged.
        if result.is_err() {
            log::log(format!("Embedded player ignored mpv option '{name}'"));
        }
    }
    // To try something without building again: "name=value;name=value"
    #[cfg(debug_assertions)]
    for (name, value) in std::env::var("MANGOIPTV_MPV").iter().flat_map(|x| x.split(';')).filter_map(|x| x.split_once('=')) {
        println!("[embedded timing] {name} is {:?}", player.set(name, value).map(|_| value));
    }
    for setting in &stream.initial {
        setting.apply(player)?;
    }
    if stream.start_close_to_live {
        player.set("pause", "yes")?;
    }
    if !stream.live && !stream.old_places {
        player.set("resume-playback", "no")?;
    }
    if let Some(start) = stream.start {
        player.set("start", &start.to_string())?;
    }
    load(player, &stream.urls)
}

fn load(player: &Player, urls: &[String]) -> Result<()> {
    for (i, url) in urls.iter().enumerate() {
        let mode = if i == 0 { "replace" } else { "append" };
        player
            .command("loadfile", &[json!(url), json!(mode)])
            .map_err(|_| anyhow!("Failed to load the stream"))?;
    }
    Ok(())
}

/// When nothing at all arrived. Not while something else plays or records, as that would be interrupted.
fn renew_vpn(player: &Player) -> bool {
    let alone = lock(&ACTIVE).len() == 1 && !scheduled::is_recording();
    alone && player.number("demuxer-cache-duration").is_none() && vpn::renew()
}

/// Goes on over the VPN, or without it.
fn reroute(player: &Player, active: &Active, stream: &Stream) -> Result<()> {
    active.opened.fetch_add(1, Ordering::Relaxed);
    stream.urls.iter().try_for_each(|url| vpn::check_address(url))?;
    player.set("http-proxy", &vpn::get_proxy()?.unwrap_or_default())?;
    if stream.live {
        return reconnect(player, active, &stream.urls);
    }
    if let Some(position) = player.number("time-pos") {
        player.set("start", &position.to_string())?;
    }
    let index = player.number("playlist-pos").unwrap_or_default().max(0.0) as i64;
    player.command("playlist-play-index", &[json!(index)])
}

fn reconnect(player: &Player, active: &Active, urls: &[String]) -> Result<()> {
    active.opened.fetch_add(1, Ordering::Relaxed);
    if let Some(recording) = lock(&active.recording).as_mut() {
        recording.start_next_part(player)?;
    }
    load(player, urls)
}

fn keep_recording(player: &Player, active: &Active) {
    let mut recording = lock(&active.recording);
    let Some(recording) = recording.as_mut() else {
        return;
    };
    if let Some(position) = player.number("time-pos") {
        recording.watch(position);
    }
    recording.put_on_list(player, &active.channel);
    let size = std::fs::metadata(recording.file()).map_or(0, |file| file.len());
    let buffered = player.number("demuxer-cache-duration").unwrap_or_default();
    let is_playing = player.flag("core-idle") == Some(false);
    let played = if is_playing { POLL.as_secs_f64() } else { 0.0 };
    if recording.has_stalled(size, buffered, played)
        && recording.start_next_part(player).is_err()
    {
        log::log("Failed to continue the recording in a new file".to_string());
    }
}

/// Lets it go on from there the next time, and tells the page. `watched` is how long it has played now.
async fn save_place(player: &Player, stream: &Stream, active: &Active, place: Option<Place>, watched: Duration) {
    let Some(place) = place else { return };
    let Some(Item { id, key: Some(key) }) = stream.items.get(place.item) else {
        return;
    };
    let key = key.clone();
    let credits = lock(&active.credits).filter(|x| x.0 == *id).map(|x| x.1);
    let save = move || progress::save(&key, place.position, place.duration, credits, watched >= STARTED_AFTER);
    match tauri::async_runtime::spawn_blocking(save).await.map_err(Into::into).and_then(|x| x) {
        Ok(Some(progress)) => _ = player.app.emit_to(WINDOW, PROGRESS_EVENT, json!({ "id": id, "progress": progress })),
        Ok(None) => {}
        Err(e) => log::log(format!("Failed to save how far it was watched: {e:#}")),
    }
}

/// Closed captions of American TV say where on the screen they belong, often at the left, and have invisible spaces in front.
/// So this draws them itself, in the middle, like other subtitles. Stops when it's dropped.
struct Captions {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Captions {
    fn is_needed(tracks: &[Track]) -> bool {
        tracks.iter().any(|x| x.kind == "sub" && x.selected && x.codec.as_deref() == Some(CAPTIONS))
    }

    fn start(player: &Player) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (player, stopped) = (player.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            _ = player.set("sub-visibility", "no");
            let mut look = CaptionLook::get(&player);
            let mut shown = String::new();
            for poll in 1.. {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                if poll % CAPTIONS_POLLS_PER_LOOK == 0 {
                    look = CaptionLook::get(&player);
                }
                let caption = look.format(&player.text("sub-text").unwrap_or_default());
                if caption != shown {
                    draw_caption(&player, &caption);
                    shown = caption;
                }
                std::thread::sleep(CAPTIONS_POLL);
            }
            draw_caption(&player, "");
            _ = player.set("sub-visibility", "yes");
        });
        Self { stop, thread: Some(thread) }
    }
}

impl Drop for Captions {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The player may be closed after this, so nothing may still use it. That takes only a moment.
        _ = self.thread.take().map(JoinHandle::join);
    }
}

fn draw_caption(player: &Player, text: &str) {
    let format = if text.is_empty() { "none" } else { "ass-events" };
    let arguments = [json!(CAPTIONS_OVERLAY), json!(format), json!(text), json!("0"), json!("720")];
    if let Err(e) = player.command("osd-overlay", &arguments) {
        log::log(format!("Captions can't be shown: {e:#}"));
    }
}

/// Like mpv's own subtitles.
struct CaptionLook {
    scale: f64,
    /// Percentage of the height, from the top.
    place: f64,
    /// "#AARRGGBB"
    colour: String,
    background: Option<String>,
    /// Of the window, compared to its height.
    width: f64,
}

impl CaptionLook {
    fn get(player: &Player) -> Self {
        let has_box = player.text("sub-border-style").is_some_and(|x| x != NO_BOX);
        let size = player.number("osd-width").zip(player.number("osd-height")).filter(|x| x.1 > 0.0);
        Self {
            scale: player.number("sub-scale").unwrap_or(1.0),
            place: player.number("sub-pos").unwrap_or(100.0),
            colour: player.text("sub-color").unwrap_or_else(|| WHITE.to_string()),
            background: has_box.then(|| player.text("sub-back-color")).flatten(),
            width: size.map_or(16.0 / 9.0, |(width, height)| width / height),
        }
    }

    /// In the language of subtitles (ASS), on a screen that is 720 high.
    fn format(&self, text: &str) -> String {
        let lines: Vec<String> = text
            .lines()
            .map(|x| x.trim().replace('\\', "").replace('{', "(").replace('}', ")"))
            .filter(|x| !x.is_empty())
            .collect();
        if lines.is_empty() {
            return String::new();
        }
        let size = 38.0 * self.scale;
        // Never past the top.
        let bottom = (720.0 * self.place / 100.0 - 34.0).max(size * 1.25 * lines.len() as f64 + 12.0);
        let (red_green_blue, _) = to_ass_colour(&self.colour);
        let edge = match &self.background {
            // A wide edge around the letters, which makes a box.
            Some(colour) => {
                let (colour, see_through) = to_ass_colour(colour);
                format!("\\bord{:.1}\\3c{colour}\\3a{see_through}", size * 0.25)
            }
            None => "\\bord1.65".to_string(),
        };
        format!(
            "{{\\an2\\pos({:.0},{bottom:.0})\\q0\\fnsans-serif\\fs{size:.1}\\shad0{edge}\\1c{red_green_blue}}}{}",
            360.0 * self.width,
            lines.join("\\N")
        )
    }
}

/// The colour, and how much shows through it. ASS has both the other way round.
fn to_ass_colour(colour: &str) -> (String, String) {
    let number = u32::from_str_radix(colour.trim_start_matches('#'), 16).unwrap_or(u32::MAX);
    let [alpha, red, green, blue] = number.to_be_bytes();
    (format!("&H{blue:02X}{green:02X}{red:02X}&"), format!("&H{:02X}&", 255 - alpha))
}

struct Snapshot {
    idle: bool,
    playing: bool,
    state: PlayerState,
}

fn get_snapshot(player: &Player, active: &Active, live: bool, was_ready: bool) -> Option<Snapshot> {
    let idle = player.flag("idle-active")?;
    let position = player.number("time-pos");
    // As text (JSON), because the "node" format can't be used.
    let tracks: Vec<Track> = player.text("track-list")
        .and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|track| serde_json::from_value(track).ok())
        .map(|mut track: Track| {
            if track.codec.as_deref() == Some(CAPTIONS) {
                track.title.get_or_insert_with(|| "Closed captions".to_string());
            }
            track
        })
        .collect();
    // Radio channels have no picture to wait for.
    let has_picture = player.text("video-out-params/w").is_some()
        || (!tracks.is_empty() && !tracks.iter().any(|t| t.kind == "video"));
    let playing = !idle && position.is_some();
    let ready = was_ready || (playing && has_picture);
    let buffer = get_buffer(player);
    let (rewindable, behind) = buffer
        .as_ref()
        .map(|(position, range)| (position - range.start, range.end - position))
        .unwrap_or_default();
    let timeline = |value: Option<f64>| if live { 0 } else { value.unwrap_or(0.0) as i64 };
    let count = |name: &str| player.number(name).unwrap_or_default().max(0.0) as i64;
    let state = PlayerState {
        session: active.session,
        ready,
        live,
        buffering: ready && playing && player.flag("paused-for-cache") == Some(true),
        reconnecting: ready && live && !playing,
        recording: lock(&active.recording)
            .as_ref()
            .map(|r| r.path.to_string_lossy().to_string()),
        episode: count("playlist-pos"),
        episodes: count("playlist-count"),
        position: timeline(position),
        duration: timeline(player.number("duration")),
        seekable: !live && is_fully_seekable(player),
        paused: speaker::is_paused(active.session).unwrap_or(player.flag("pause")?),
        volume: player.number("volume")?,
        rewindable: rewindable.max(0.0) as i64,
        behind: behind.max(0.0) as i64,
        received: buffer
            .filter(|_| live)
            .map(|(_, range)| (range.end * 10.0).round() / 10.0),
        resumed: 0,
        started: false,
        tracks: tracks.into_iter().filter(|t| t.kind != "video").collect(),
    };
    Some(Snapshot {
        idle,
        playing,
        state,
    })
}

/// Smoothness figures for development builds. Never print the stream address here.
#[cfg(debug_assertions)]
fn print_stats(player: &Player) {
    let stats: Vec<String> = [
        "width",
        "height",
        "container-fps",
        "estimated-vf-fps",
        "display-fps",
        "hwdec-current",
        "video-params/hw-pixelformat",
        "video-params/primaries",
        "video-params/gamma",
        "video-target-params/gamma",
        "demuxer-cache-duration",
        "frame-drop-count",
        "decoder-frame-drop-count",
        "mistimed-frame-count",
        "avsync",
        "osd-width",
        "osd-height",
        "scale",
        "dscale",
        "correct-downscaling",
        "current-tracks/sub/codec",
    ]
    .iter()
    .map(|name| {
        let value = player.text(name).unwrap_or_else(|| "-".to_string());
        format!("{name}={value}")
    })
    .collect();
    eprintln!("[embedded stats] {} {}", player.label, stats.join(" "));
    #[cfg(target_os = "macos")]
    if let Some(renderer) = video_area::get_renderer(player.label) {
        eprintln!("[mac video] {} {}", player.label, renderer.get_figures());
    }
}

#[cfg(debug_assertions)]
fn debug_log_path(label: &str) -> Option<PathBuf> {
    let dir = crate::app_dirs::project_dirs().ok()?.cache_dir().join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(format!("{label}-debug.log")))
}

/// Prints mpv's warnings with addresses removed, then deletes its log, which holds the login.
#[cfg(debug_assertions)]
fn report_problems(label: &str) {
    let Some(path) = debug_log_path(label) else { return };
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
    use super::{CacheRange, CacheState, PlayerSetting, Recording, split_args};
    use std::path::PathBuf;

    #[test]
    fn reconnects_record_to_new_files() {
        let mut recording = Recording::new("videos/match.mp4".into());
        assert_eq!(recording.file(), PathBuf::from("videos/match.mp4"));
        recording.part = 2;
        assert_eq!(recording.file(), PathBuf::from("videos/match (part 2).mp4"));
    }

    #[test]
    fn notices_a_recording_that_stopped_growing() {
        let mut recording = Recording::new("match.mp4".into());
        // Not started yet.
        assert!(!recording.has_stalled(0, 0.0, 60.0));
        // Playing what came with the last burst, until the next one.
        assert!(!recording.has_stalled(500, 12.0, 0.25));
        assert!(!recording.has_stalled(500, 1.0, 11.0));
        assert!(!recording.has_stalled(900, 12.0, 0.25));
        // Paused, or waiting for the stream.
        assert!(!recording.has_stalled(900, 0.0, 0.0));
        // Playing something that isn't in the file.
        assert!(!recording.has_stalled(900, 0.0, 14.0));
        assert!(recording.has_stalled(900, 0.0, 3.0));
    }

    #[test]
    fn keeps_what_was_watched() {
        let memory = |start, end| CacheRange { start, end };
        let mut recording = Recording::new("match.mp4".into());
        assert_eq!(recording.get_part_to_keep(&memory(0.0, 90.0)), None);
        recording.watched = Some((30.0, 30.0));
        recording.watch(40.0);
        // Rewound.
        recording.watch(35.0);
        assert_eq!(recording.get_part_to_keep(&memory(0.0, 90.0)), Some((30.0, 40.0)));
        // Nothing to cut off, and the start no longer in memory.
        assert_eq!(recording.get_part_to_keep(&memory(0.0, 40.5)), None);
        assert_eq!(recording.get_part_to_keep(&memory(31.0, 90.0)), None);
    }

    #[test]
    fn captions_lose_their_invisible_spaces() {
        let mut look = super::CaptionLook {
            scale: 1.0,
            place: 100.0,
            colour: "#FFFFE04A".to_string(),
            background: None,
            width: 2.0,
        };
        let text = "\u{a0} \u{a0} No, no.\n\n\u{a0} {Really}";
        assert_eq!(
            look.format(text),
            r"{\an2\pos(720,686)\q0\fnsans-serif\fs38.0\shad0\bord1.65\1c&H4AE0FF&}No, no.\N(Really)"
        );
        assert_eq!(look.format("\u{a0} \n"), "");
        look.background = Some("#99000000".to_string());
        assert!(look.format(text).contains(r"\bord9.5\3c&H000000&\3a&H66&"));
    }

    #[test]
    fn uses_less_memory_on_small_pcs() {
        assert_eq!(super::get_buffers(32 << 30), (768, 1024));
        assert_eq!(super::get_buffers(8 << 30), (341, 454));
        assert_eq!(super::get_buffers(2 << 30), (128, 170));
    }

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
            (r#"{"name":"brightness","value":-20}"#, ("brightness", "-20")),
            (r#"{"name":"deinterlace","value":true}"#, ("deinterlace", "auto")),
            (r#"{"name":"audiodelay","value":0.3}"#, ("audio-delay", "0.3")),
            (r#"{"name":"speed","value":50}"#, ("speed", "4")),
            (r#"{"name":"subtitlesize","value":1.4}"#, ("sub-scale", "1.4")),
        ];
        for (page, (name, value)) in cases {
            let setting: PlayerSetting = serde_json::from_str(page).unwrap();
            assert_eq!(setting.to_properties(), [(name, value.to_string())]);
        }
        let fill: PlayerSetting = serde_json::from_str(r#"{"name":"shape","value":"fill"}"#).unwrap();
        let expected = [("keepaspect", "yes".to_string()), ("panscan", "1".to_string())];
        assert_eq!(fill.to_properties(), expected);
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
