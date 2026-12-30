//! Tells the speaker what to do, and makes the picture wait for it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::find::{Speaker, resolve};
use super::protocol::{CONNECTION, Connection, MEDIA, Message, PLATFORM, RECEIVER};
use super::sound::{KIND, Server, Sound};
use super::{Cast, Command, MAX_SHIFT};
use crate::log;

/// Google's own app for playing things, which every Chromecast has.
const PLAYER_APP: &str = "CC1AD845";
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(12);
const TICK: Duration = Duration::from_millis(250);
/// How often to ask the speaker where it is. More often just after it started.
const ASK_EVERY: Duration = Duration::from_millis(1000);
const ASK_OFTEN: Duration = Duration::from_millis(300);
const JUST_STARTED: Duration = Duration::from_secs(4);
/// The sound begins this much before the picture, so the picture can start again without skipping anything.
const LEAD: f64 = 0.8;
/// Further apart than this, someone skipped.
const SKIPPED: f64 = 3.0;
/// Closer than this is corrected by playing a little faster or slower, which nobody sees.
const CLOSE: f64 = 0.25;
const OUT_OF_STEP: f64 = 0.045;
const IN_STEP: f64 = 0.015;
const MAX_HURRY: f64 = 0.03;
/// A jump forward takes a moment, so it goes further and then waits.
const JUMP_AHEAD: f64 = 1.0;
/// Skipping several times in a row should start the sound only once.
const SETTLE: Duration = Duration::from_millis(500);
/// News that crossed with an order.
const CROSSED: Duration = Duration::from_millis(2500);
const VOLUME_EVERY: Duration = Duration::from_millis(150);
const VOLUME_CROSSED: Duration = Duration::from_millis(1500);
/// By then the speaker would have asked for the sound, unless a firewall is in the way.
const EXPECT_REQUEST: Duration = Duration::from_secs(5);
const LOAD_AGAIN: Duration = Duration::from_secs(12);
const GIVE_UP_REQUEST: Duration = Duration::from_secs(90);
/// Waiting longer than this with enough sound on this PC means that it's stuck.
const STUCK: Duration = Duration::from_secs(20);
const MAX_FAILURES: u32 = 3;
/// Playing this long makes up for earlier failures.
const PLAYS_WELL: Duration = Duration::from_secs(20);

/// The video that the sound belongs to.
pub trait Video: Send + Sync {
    fn look(&self) -> impl Future<Output = Result<View>> + Send;
    fn pause(&self, on: bool) -> impl Future<Output = Result<()>> + Send;
    /// Makes it silent on this PC, and ready for `send_sound`.
    fn prepare(&self) -> impl Future<Output = Result<()>> + Send;
    fn set_speed(&self, speed: f64) -> impl Future<Output = Result<()>> + Send;
    fn jump(&self, to: f64) -> impl Future<Output = Result<()>> + Send;
    /// Sends what is in memory from there on to an address, and what arrives later. Returns the moment it
    /// begins with, which can be a bit earlier.
    fn send_sound(&self, from: f64, target: String) -> impl Future<Output = Result<f64>> + Send;
    fn stop_sending(&self) -> impl Future<Output = Result<()>> + Send;
    fn tell_page(&self, news: &News);
}

/// What the video is doing.
#[derive(Debug, Clone)]
pub struct View {
    pub at: Instant,
    /// None while nothing is open, such as during a reconnect.
    pub position: Option<f64>,
    /// The first and last moment in memory.
    pub memory: Option<(f64, f64)>,
    /// None for a live channel.
    pub duration: Option<f64>,
    pub seeking: bool,
    /// Changes when something else starts: a reconnect, the next episode or another language.
    pub mark: (u32, i64, i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Starting,
    /// The speaker can't reach this PC, or not yet.
    Blocked,
    Playing,
}

/// Matches `SpeakerNews` in speaker.service.ts
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct News {
    pub phase: Phase,
    /// From 0 to 100.
    pub volume: Option<i64>,
    pub muted: bool,
    /// Some only have the volume button of what they're connected to.
    pub fixed: bool,
}

pub struct Keeper<V: Video> {
    video: V,
    cast: Arc<Cast>,
    commands: mpsc::UnboundedReceiver<Command>,
    connection: Connection,
    server: Server,
    speaker: Speaker,
    title: String,
    shift: f64,
    news: News,
    told: Option<News>,
    request: u64,
    /// The app on the speaker.
    app: String,
    transport: String,
    /// The app was closed or taken over, so it's no longer ours to stop.
    gone: bool,

    sound: Option<Sound>,
    url: String,
    /// What the speaker calls it.
    media: Option<i64>,
    /// The number of the last request to play something, until it's answered.
    load: Option<u64>,
    loaded_at: Instant,
    begun_at: Instant,
    failures: u32,

    playing: bool,
    playing_since: Instant,
    waiting_since: Instant,
    finished: bool,
    /// Seconds into the sound when it last told.
    played: f64,
    /// Those seconds, minus the time since `epoch`.
    samples: VecDeque<f64>,
    epoch: Instant,
    asked_at: Instant,
    ordered_at: Instant,

    /// The picture is waiting.
    held: bool,
    release_at: Option<Instant>,
    hurrying: bool,
    errors: VecDeque<f64>,
    mark: Option<(u32, i64, i64)>,
    /// Where the picture is since when, before the sound starts again from there.
    settling: Option<(f64, Instant)>,

    volume: Option<f64>,
    volume_at: Instant,
}

/// The one in the middle, so a few odd ones don't matter.
fn get_median(samples: &VecDeque<f64>) -> Option<f64> {
    let mut sorted: Vec<f64> = samples.iter().copied().collect();
    sorted.sort_by(f64::total_cmp);
    sorted.get(sorted.len() / 2).copied()
}

fn find_app(status: &Value) -> Option<(String, String)> {
    let apps = status["status"]["applications"].as_array()?;
    let app = apps.iter().find(|x| x["appId"] == PLAYER_APP)?;
    Some((app["sessionId"].as_str()?.into(), app["transportId"].as_str()?.into()))
}

impl<V: Video> Keeper<V> {
    pub(super) async fn connect(
        video: V,
        cast: Arc<Cast>,
        commands: mpsc::UnboundedReceiver<Command>,
        speaker: Speaker,
        title: String,
        shift: f64,
    ) -> Result<Self> {
        let connection = open(&speaker).await?;
        let server = Server::start(connection.local).await?;
        let now = Instant::now();
        let mut keeper = Self {
            video,
            cast,
            commands,
            connection,
            server,
            speaker,
            title,
            shift: shift.clamp(-MAX_SHIFT, MAX_SHIFT),
            news: News { phase: Phase::Starting, volume: None, muted: false, fixed: false },
            told: None,
            request: 0,
            app: String::new(),
            transport: String::new(),
            gone: false,
            sound: None,
            url: String::new(),
            media: None,
            load: None,
            loaded_at: now,
            begun_at: now,
            failures: 0,
            playing: false,
            playing_since: now,
            waiting_since: now,
            finished: false,
            played: 0.0,
            samples: VecDeque::new(),
            epoch: now,
            asked_at: now,
            ordered_at: now,
            held: false,
            release_at: None,
            hurrying: false,
            errors: VecDeque::new(),
            mark: None,
            settling: None,
            volume: None,
            volume_at: now - VOLUME_CROSSED,
        };
        keeper.launch().await?;
        Ok(keeper)
    }

    fn name(&self) -> &str {
        &self.speaker.name
    }

    fn ask(&mut self, to: &str, namespace: &str, mut payload: Value) -> u64 {
        self.request += 1;
        payload["requestId"] = json!(self.request);
        self.connection.send(to, namespace, &payload);
        self.request
    }

    async fn launch(&mut self) -> Result<()> {
        let request = self.ask(PLATFORM, RECEIVER, json!({ "type": "LAUNCH", "appId": PLAYER_APP }));
        // An app that was open already can be about to close, so it waits for the answer. Not all give one.
        let mut other = None;
        let launched = async {
            loop {
                let message = self.connection.receive().await?.json();
                self.take_volume(&message);
                other = find_app(&message);
                if other.is_some() && message["requestId"] == json!(request) {
                    return other.clone();
                }
                if message["type"] == "LAUNCH_ERROR" {
                    return None;
                }
            }
        };
        let app = timeout(LAUNCH_TIMEOUT, launched).await.unwrap_or(None).or(other);
        let Some((app, transport)) = app else {
            bail!("{} didn't want to play. Try again in a moment", self.name());
        };
        self.connection.join(&transport);
        (self.app, self.transport) = (app, transport);
        Ok(())
    }

    /// Until something ends it. That's always an error, as stopping on purpose is done from outside.
    pub async fn keep(&mut self) -> Result<()> {
        self.hold().await?;
        self.video.prepare().await?;
        self.video.set_speed(1.0).await?;
        self.tell();
        let mut next_tick = Instant::now();
        loop {
            let wake = self.release_at.map_or(next_tick, |x| x.min(next_tick));
            tokio::select! {
                message = self.connection.receive() => match message {
                    Some(message) => self.hear(&message)?,
                    None => self.connect_again().await?,
                },
                Some(command) = self.commands.recv() => self.obey(command).await?,
                _ = sleep_until(wake) => {}
            }
            if self.release_at.is_some_and(|x| x <= Instant::now()) {
                self.release().await?;
            }
            if next_tick <= Instant::now() {
                self.tick().await?;
                next_tick = Instant::now() + TICK;
            }
            self.send_volume();
            self.tell();
        }
    }

    /// Gives the sound back to this PC.
    pub async fn end(mut self) {
        if !self.gone {
            let payload = json!({ "type": "STOP", "sessionId": self.app });
            self.ask(PLATFORM, RECEIVER, payload);
        }
        self.sound = None;
        // These fail when the video was closed, which is fine.
        _ = self.video.stop_sending().await;
        _ = self.video.set_speed(1.0).await;
        if !self.is_paused() {
            _ = self.video.pause(false).await;
        }
        self.connection.close().await;
    }

    fn tell(&mut self) {
        if self.told.as_ref() != Some(&self.news) {
            self.video.tell_page(&self.news);
            self.told = Some(self.news.clone());
        }
    }

    fn is_paused(&self) -> bool {
        self.cast.paused.load(Ordering::Relaxed)
    }

    #[cfg(debug_assertions)]
    pub fn sound_start(&self) -> Option<f64> {
        self.sound.as_ref().map(|x| x.start)
    }

    // The speaker

    fn hear(&mut self, message: &Message) -> Result<()> {
        let payload = message.json();
        let kind = payload["type"].as_str().unwrap_or_default();
        match (message.namespace.as_str(), kind) {
            (RECEIVER, "RECEIVER_STATUS") => {
                self.take_volume(&payload);
                if find_app(&payload).is_none_or(|x| x.0 != self.app) {
                    return self.taken();
                }
            }
            (CONNECTION, "CLOSE") if message.source == self.transport => return self.taken(),
            (MEDIA, "MEDIA_STATUS") => {
                for status in payload["status"].as_array().into_iter().flatten() {
                    self.take_status(status, &payload["requestId"])?;
                }
            }
            (MEDIA, "LOAD_FAILED") if self.is_answer(&payload["requestId"]) => self.fail()?,
            _ => {}
        }
        Ok(())
    }

    fn taken(&mut self) -> Result<()> {
        self.gone = true;
        bail!("{} was stopped or is playing something else. The sound is back on this PC", self.name())
    }

    fn is_answer(&self, request: &Value) -> bool {
        self.load.is_some_and(|x| *request == json!(x))
    }

    fn take_volume(&mut self, payload: &Value) {
        let volume = &payload["status"]["volume"];
        // Otherwise the slider would jump back while it's being moved.
        if !volume.is_object() || self.volume.is_some() || self.volume_at.elapsed() < VOLUME_CROSSED {
            return;
        }
        if let Some(level) = volume["level"].as_f64() {
            self.news.volume = Some((level * 100.0).round() as i64);
        }
        self.news.muted = volume["muted"] == true;
        self.news.fixed = volume["controlType"] == "fixed";
    }

    fn take_status(&mut self, status: &Value, request: &Value) -> Result<()> {
        let id = status["mediaSessionId"].as_i64();
        let state = status["playerState"].as_str().unwrap_or_default();
        if id.is_none() || id != self.media {
            let address = status["media"]["contentId"].as_str();
            // The last sound also ends now, which isn't news.
            let ended = matches!(status["idleReason"].as_str(), Some("INTERRUPTED" | "CANCELLED"));
            let ours = address.map_or(self.is_answer(request), |x| x == self.url);
            if id.is_some() && self.load.is_some() && ours && !ended {
                self.media = id;
                self.load = None;
            } else if self.load.is_none() && self.media.is_some() && address.is_some_and(|x| x != self.url) && state == "PLAYING" {
                return self.taken();
            } else {
                return Ok(());
            }
        }
        let played = status["currentTime"].as_f64();
        self.played = played.unwrap_or(self.played);
        // The sound is about to start from somewhere else.
        let ours = self.settling.is_none();
        let crossed = self.ordered_at.elapsed() < CROSSED;
        match state {
            "PLAYING" => {
                if !self.playing {
                    self.playing = true;
                    self.playing_since = Instant::now();
                    self.samples.clear();
                    self.errors.clear();
                }
                if let Some(played) = played {
                    self.samples.push_back(played - self.epoch.elapsed().as_secs_f64());
                    if self.samples.len() > 7 {
                        self.samples.pop_front();
                    }
                }
                // Someone said "OK Google, play", for example.
                if ours && !crossed && self.is_paused() {
                    self.cast.paused.store(false, Ordering::Relaxed);
                }
                if ours {
                    self.news.phase = Phase::Playing;
                }
            }
            "PAUSED" => {
                let paused_there = self.playing && ours && !crossed;
                self.stop_playing();
                if paused_there {
                    self.cast.paused.store(true, Ordering::Relaxed);
                }
                if ours {
                    self.news.phase = Phase::Playing;
                }
            }
            "IDLE" => {
                self.stop_playing();
                match status["idleReason"].as_str() {
                    Some("FINISHED") => self.finished = true,
                    Some("ERROR") => self.fail()?,
                    // Only when nothing new was asked of it.
                    Some("CANCELLED" | "INTERRUPTED") if self.load.is_none() && ours => return self.taken(),
                    _ => {}
                }
            }
            _ => self.stop_playing(),
        }
        Ok(())
    }

    fn stop_playing(&mut self) {
        if self.playing {
            self.playing = false;
            self.waiting_since = Instant::now();
        }
    }

    /// Tries again, unless that's no use.
    fn fail(&mut self) -> Result<()> {
        let reached = self.sound.as_ref().is_some_and(Sound::was_requested);
        self.load = None;
        self.media = None;
        self.stop_playing();
        // `tick` tries that again for a while.
        if !reached {
            return Ok(());
        }
        self.failures += 1;
        if self.failures > MAX_FAILURES {
            bail!("{} can't play the sound of this video", self.name());
        }
        self.settling = Some((f64::INFINITY, Instant::now()));
        Ok(())
    }

    async fn connect_again(&mut self) -> Result<()> {
        for _ in 0..4 {
            sleep(Duration::from_secs(2)).await;
            let Ok(connection) = open(&self.speaker).await else {
                continue;
            };
            self.connection = connection;
            self.ask(PLATFORM, RECEIVER, json!({ "type": "GET_STATUS" }));
            let status = async {
                loop {
                    let message = self.connection.receive().await?.json();
                    if message["type"] == "RECEIVER_STATUS" {
                        return Some(message);
                    }
                }
            };
            let Some(status) = timeout(Duration::from_secs(5), status).await.ok().flatten() else {
                continue;
            };
            let Some((_, transport)) = find_app(&status).filter(|x| x.0 == self.app) else {
                return self.taken();
            };
            self.connection.join(&transport);
            self.transport = transport;
            self.samples.clear();
            return Ok(());
        }
        bail!("Lost the connection to {}. The sound is back on this PC", self.name())
    }

    fn order(&mut self, kind: &str) {
        self.ordered_at = Instant::now();
        if let Some(media) = self.media {
            let transport = self.transport.clone();
            self.ask(&transport, MEDIA, json!({ "type": kind, "mediaSessionId": media }));
        }
    }

    fn send_load(&mut self) {
        let Some(sound) = &self.sound else {
            return;
        };
        self.url = self.server.get_url(sound);
        let payload = json!({
            "type": "LOAD",
            "sessionId": self.app,
            "autoplay": !self.is_paused(),
            "media": {
                "contentId": self.url,
                "contentType": KIND,
                "streamType": "BUFFERED",
                "metadata": { "metadataType": 0, "title": self.title, "subtitle": "Mango IPTV Player" },
            },
        });
        let transport = self.transport.clone();
        self.media = None;
        self.load = Some(self.ask(&transport, MEDIA, payload));
        self.loaded_at = Instant::now();
        self.ordered_at = Instant::now();
        self.waiting_since = Instant::now();
    }

    async fn obey(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Pause(on) => {
                self.order(if on { "PAUSE" } else { "PLAY" });
                self.waiting_since = Instant::now();
                self.samples.clear();
                // The picture goes on once the speaker does.
                self.hold().await?;
                if !on {
                    self.stop_playing();
                }
            }
            Command::Volume(volume) => {
                self.volume = Some(volume.clamp(0.0, 100.0));
                self.news.volume = Some(volume.round() as i64);
            }
            Command::Mute(on) => {
                self.volume_at = Instant::now();
                self.news.muted = on;
                self.ask(PLATFORM, RECEIVER, json!({ "type": "SET_VOLUME", "volume": { "muted": on } }));
            }
            Command::Shift(seconds) => {
                self.shift = seconds.clamp(-MAX_SHIFT, MAX_SHIFT);
                self.errors.clear();
            }
        }
        Ok(())
    }

    /// Not for every step of a slider.
    fn send_volume(&mut self) {
        if self.volume_at.elapsed() < VOLUME_EVERY {
            return;
        }
        if let Some(volume) = self.volume.take() {
            self.volume_at = Instant::now();
            self.ask(PLATFORM, RECEIVER, json!({ "type": "SET_VOLUME", "volume": { "level": volume / 100.0 } }));
        }
    }

    // The picture

    async fn hold(&mut self) -> Result<()> {
        self.release_at = None;
        self.errors.clear();
        if !self.held {
            self.held = true;
            self.video.pause(true).await?;
        }
        self.stop_hurrying().await
    }

    async fn release(&mut self) -> Result<()> {
        self.release_at = None;
        self.errors.clear();
        if self.held {
            self.held = false;
            self.video.pause(false).await?;
        }
        Ok(())
    }

    async fn stop_hurrying(&mut self) -> Result<()> {
        if self.hurrying {
            self.hurrying = false;
            self.video.set_speed(1.0).await?;
        }
        Ok(())
    }

    /// Seconds into the sound, at that time.
    fn get_played(&self, at: Instant) -> f64 {
        match get_median(&self.samples) {
            Some(sample) if self.playing => sample + at.saturating_duration_since(self.epoch).as_secs_f64(),
            _ => self.played,
        }
    }

    async fn tick(&mut self) -> Result<()> {
        self.ask_status();
        let view = self.video.look().await?;
        let Some(position) = view.position else {
            // The sound of what comes next has to start again.
            self.mark = None;
            self.news.phase = Phase::Starting;
            return Ok(());
        };
        if self.mark != Some(view.mark) {
            self.mark = Some(view.mark);
            self.start_again(position).await?;
        }
        if let Some((at, since)) = self.settling {
            self.hold().await?;
            if (position - at).abs() > 0.3 || view.seeking {
                self.settling = Some((position, Instant::now()));
            } else if since.elapsed() >= SETTLE {
                self.settling = None;
                self.begin(position, &view).await?;
            }
            return Ok(());
        }
        if self.expect_request()? {
            return Ok(());
        }
        let Some(start) = self.sound.as_ref().map(|x| x.start) else {
            return Ok(());
        };
        if self.playing && self.playing_since.elapsed() > PLAYS_WELL {
            self.failures = 0;
        }
        let to_come = view.memory.map_or(0.0, |x| x.1 - position);
        if self.finished {
            return if view.duration.is_some_and(|x| x - position < SKIPPED + LEAD) {
                self.stop_hurrying().await?;
                self.release().await
            } else if to_come > SKIPPED {
                self.start_again(position).await
            } else {
                Ok(())
            };
        }

        // Seconds that the picture is ahead of the sound.
        let ahead = position - (start + self.get_played(view.at) + self.shift);
        if ahead.abs() > SKIPPED + self.shift.abs() {
            return self.start_again(position).await;
        }
        if self.is_paused() || !self.playing {
            let stuck = !self.is_paused() && self.waiting_since.elapsed() > STUCK && to_come > SKIPPED;
            if stuck {
                self.fail()?;
            }
            return self.hold().await;
        }
        if view.seeking {
            return Ok(());
        }
        self.keep_in_step(position, ahead, &view).await
    }

    async fn keep_in_step(&mut self, position: f64, ahead: f64, view: &View) -> Result<()> {
        if self.held {
            if ahead >= 0.0 {
                self.release_at = Some(view.at + Duration::from_secs_f64(ahead));
                return Ok(());
            }
            return if ahead < -CLOSE { self.jump(position - ahead, view).await } else { self.release().await };
        }
        // One odd answer of the speaker shouldn't make the picture jump.
        self.errors.push_back(ahead);
        if self.errors.len() > 5 {
            self.errors.pop_front();
        }
        if self.errors.len() < 4 {
            return Ok(());
        }
        let ahead = self.errors.iter().sum::<f64>() / self.errors.len() as f64;
        #[cfg(debug_assertions)]
        println!("[speaker timing] at {position:.2} the picture is {:.0} ms ahead", ahead * 1000.0);
        if ahead > CLOSE {
            self.hold().await?;
            self.release_at = Some(Instant::now() + Duration::from_secs_f64(ahead));
        } else if ahead < -CLOSE {
            self.hold().await?;
            self.jump(position - ahead, view).await?;
        } else if ahead.abs() < IN_STEP {
            self.stop_hurrying().await?;
        } else if self.hurrying || ahead.abs() > OUT_OF_STEP {
            self.hurrying = true;
            let hurry = (ahead * 0.5).clamp(-MAX_HURRY, MAX_HURRY);
            self.video.set_speed(1.0 - hurry).await?;
        }
        Ok(())
    }

    /// Past where the sound is, to wait for it there.
    async fn jump(&mut self, sound: f64, view: &View) -> Result<()> {
        let to = sound + JUMP_AHEAD;
        if view.memory.is_some_and(|x| to > x.1 - 0.5) {
            return self.release().await;
        }
        self.video.jump(to).await
    }

    fn ask_status(&mut self) {
        let just_started = !self.playing || self.playing_since.elapsed() < JUST_STARTED;
        let every = if just_started { ASK_OFTEN } else { ASK_EVERY };
        if let Some(media) = self.media
            && self.asked_at.elapsed() >= every - TICK / 2
        {
            self.asked_at = Instant::now();
            let transport = self.transport.clone();
            self.ask(&transport, MEDIA, json!({ "type": "GET_STATUS", "mediaSessionId": media }));
        }
    }

    /// True while the speaker hasn't fetched the sound yet, for which Windows may have to be asked first.
    fn expect_request(&mut self) -> Result<bool> {
        if self.sound.as_ref().is_none_or(Sound::was_requested) {
            return Ok(false);
        }
        if self.begun_at.elapsed() > GIVE_UP_REQUEST {
            #[cfg(windows)]
            const ADVICE: &str = "Windows' firewall is in the way. In Windows, search for \"Allow an app through Windows Firewall\" and tick \
                both boxes for Mango IPTV Player";
            #[cfg(not(windows))]
            const ADVICE: &str = "its firewall is in the way. In System Settings, go to Network > Firewall > Options, and allow incoming \
                connections for Mango IPTV Player";
            bail!("{} can't reach this PC, because {ADVICE}", self.name());
        }
        if self.begun_at.elapsed() > EXPECT_REQUEST {
            self.news.phase = Phase::Blocked;
        }
        let refused = self.load.is_none() && self.media.is_none() && self.loaded_at.elapsed() > EXPECT_REQUEST;
        if refused || self.loaded_at.elapsed() > LOAD_AGAIN {
            self.send_load();
        }
        Ok(true)
    }

    /// The sound follows once the picture stays where it is.
    async fn start_again(&mut self, position: f64) -> Result<()> {
        self.hold().await?;
        if self.playing {
            self.order("PAUSE");
        }
        self.finished = false;
        self.settling = Some((position, Instant::now()));
        self.news.phase = Phase::Starting;
        Ok(())
    }

    async fn begin(&mut self, position: f64, view: &View) -> Result<()> {
        self.news.phase = Phase::Starting;
        self.tell();
        self.sound = None;
        self.server.offer(None);
        let first = view.memory.map_or(position, |x| x.0.max(0.0));
        let from = (position - LEAD).max(first).min(position);
        let video = &self.video;
        match Sound::begin(from, async |target| video.send_sound(from, target).await).await {
            Ok(sound) => {
                self.server.offer(Some(&sound));
                self.sound = Some(sound);
            }
            Err(e) => {
                log::log(format!("Failed to take the sound of the video: {e:?}"));
                self.failures += 1;
                if self.failures > MAX_FAILURES {
                    bail!("The sound of this video can't be sent to a speaker");
                }
                self.settling = Some((position, Instant::now()));
                return Ok(());
            }
        }
        #[cfg(debug_assertions)]
        println!("[speaker timing] the sound begins at {:.3}", self.sound_start().unwrap_or_default());
        self.finished = false;
        self.playing = false;
        self.played = 0.0;
        self.samples.clear();
        self.begun_at = Instant::now();
        self.send_load();
        Ok(())
    }
}

async fn open(speaker: &Speaker) -> Result<Connection> {
    // A Mac refuses this until its question about the local network was answered.
    let allowed = if cfg!(target_os = "macos") {
        ". Also check that Mango IPTV Player is on in System Settings, under Privacy & Security, Local Network"
    } else {
        ""
    };
    let problem = || format!("{} doesn't answer. Check that it's on, and on the same network as this PC{allowed}", speaker.name);
    let address = resolve(speaker).await.with_context(problem)?;
    Connection::open(address).await.map_err(|e| anyhow!(e).context(problem()))
}
