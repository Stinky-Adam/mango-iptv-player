//! A pretend Chromecast on this PC, which makes no sound.

use std::net::SocketAddr;
use std::process::{Child, Command as Program, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use rustls::ServerConfig;
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use super::keeper::{Keeper, News, Phase, Video, View};
use super::protocol::{CONNECTION, MEDIA, Message, PLATFORM, RECEIVER};
use super::{Cast, Command, from_address};

/// How long it takes to begin, as real ones do.
const SLOW_START: Duration = Duration::from_millis(1200);
const TRANSPORT: &str = "transport-1";

#[derive(Default)]
struct Playing {
    media: i64,
    url: String,
    /// Seconds into the sound, when that was, and whether it's going on.
    played: f64,
    since: Option<Instant>,
    state: &'static str,
    volume: f64,
    muted: bool,
    /// What it was told to do.
    orders: Vec<String>,
    bytes: Vec<u8>,
}

impl Playing {
    fn get_played(&self) -> f64 {
        self.played + self.since.map_or(0.0, |x| x.elapsed().as_secs_f64())
    }

    fn set_going(&mut self, on: bool) {
        self.played = self.get_played();
        self.since = on.then(Instant::now);
        self.state = if on { "PLAYING" } else { "PAUSED" };
    }

    fn status(&self, request: &Value) -> Value {
        json!({ "type": "MEDIA_STATUS", "requestId": request, "status": [{
            "mediaSessionId": self.media, "playerState": self.state, "currentTime": self.get_played(),
            "media": { "contentId": self.url },
        }] })
    }

    fn receiver_status(&self, request: &Value) -> Value {
        json!({ "type": "RECEIVER_STATUS", "requestId": request, "status": {
            "volume": { "level": self.volume, "muted": self.muted, "controlType": "attenuation" },
            "applications": [{ "appId": "CC1AD845", "sessionId": "session-1", "transportId": TRANSPORT }],
        } })
    }
}

type Shared = Arc<Mutex<Playing>>;

async fn start_pretend_speaker(address: &str) -> (SocketAddr, Shared, mpsc::UnboundedSender<Value>) {
    let provider = Arc::new(aws_lc_rs::default_provider());
    let certificate = CertificateDer::from_pem_slice(crate::vpn::TEST_CERTIFICATE.as_bytes()).unwrap();
    let key = PrivateKeyDer::from_pem_slice(crate::vpn::TEST_KEY.as_bytes()).unwrap();
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind(address).await.unwrap();
    let address = listener.local_addr().unwrap();
    let playing: Shared = Arc::new(Mutex::new(Playing { volume: 0.4, state: "IDLE", ..Playing::default() }));
    let (say, mut said) = mpsc::unbounded_channel::<Value>();
    let (shared, say_later) = (playing.clone(), say.clone());
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let Ok(stream) = acceptor.accept(stream).await else { continue };
            let (mut from, mut to) = tokio::io::split(stream);
            let (heard, mut hear) = mpsc::unbounded_channel();
            tokio::spawn(async move {
                while let Ok(length) = from.read_u32().await {
                    let mut message = vec![0; length as usize];
                    if from.read_exact(&mut message).await.is_err() || heard.send(Message::decode(&message).unwrap()).is_err() {
                        break;
                    }
                }
            });
            loop {
                let answer = tokio::select! {
                    message = hear.recv() => match message {
                        Some(message) => answer(&message, &shared, &say_later),
                        None => break,
                    },
                    Some(news) = said.recv() => Some(news),
                };
                let Some(answer) = answer else { continue };
                let media = answer["type"] == "MEDIA_STATUS";
                let message = Message {
                    source: if media { TRANSPORT } else { PLATFORM }.into(),
                    destination: "*".into(),
                    namespace: if media { MEDIA } else { RECEIVER }.into(),
                    payload: answer.to_string(),
                }
                .encode();
                _ = to.write_all(&(message.len() as u32).to_be_bytes()).await;
                _ = to.write_all(&message).await;
                _ = to.flush().await;
            }
        }
    });
    (address, playing, say)
}

fn answer(message: &Message, shared: &Shared, say: &mpsc::UnboundedSender<Value>) -> Option<Value> {
    if message.namespace != MEDIA && message.namespace != RECEIVER {
        assert!(message.namespace == CONNECTION || message.namespace.ends_with("heartbeat"));
        return None;
    }
    let payload = message.json();
    let request = payload["requestId"].clone();
    let kind = payload["type"].as_str().unwrap().to_string();
    let mut playing = shared.lock().unwrap();
    if kind != "GET_STATUS" {
        playing.orders.push(kind.clone());
    }
    match kind.as_str() {
        "SET_VOLUME" => {
            let volume = &payload["volume"];
            playing.volume = volume["level"].as_f64().unwrap_or(playing.volume);
            playing.muted = volume["muted"].as_bool().unwrap_or(playing.muted);
            Some(playing.receiver_status(&request))
        }
        "LAUNCH" => Some(playing.receiver_status(&request)),
        "LOAD" => {
            assert_eq!((message.destination.as_str(), payload["sessionId"].as_str()), (TRANSPORT, Some("session-1")));
            playing.media += 1;
            playing.url = payload["media"]["contentId"].as_str().unwrap().into();
            (playing.played, playing.since, playing.state) = (0.0, None, "BUFFERING");
            playing.bytes.clear();
            let (media, autoplay) = (playing.media, payload["autoplay"] == true);
            tokio::spawn(fetch(playing.url.clone(), shared.clone(), media));
            let (shared, say) = (shared.clone(), say.clone());
            tokio::spawn(async move {
                sleep(SLOW_START).await;
                while shared.lock().unwrap().bytes.len() < 24_000 {
                    sleep(Duration::from_millis(50)).await;
                }
                let mut playing = shared.lock().unwrap();
                if playing.media == media {
                    playing.set_going(autoplay);
                    _ = say.send(playing.status(&json!(0)));
                }
            });
            Some(playing.status(&request))
        }
        "PLAY" | "PAUSE" => {
            if playing.state != "BUFFERING" {
                playing.set_going(kind == "PLAY");
            }
            Some(playing.status(&request))
        }
        "GET_STATUS" if message.destination == TRANSPORT => Some(playing.status(&request)),
        "GET_STATUS" => Some(playing.receiver_status(&request)),
        _ => None,
    }
}

/// Keeps what it gets, without the sizes in between.
async fn fetch(url: String, shared: Shared, media: i64) {
    let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let mut stream = TcpStream::connect(host).await.unwrap();
    stream.write_all(format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nRange: bytes=0-\r\n\r\n").as_bytes()).await.unwrap();
    let mut data = tokio::io::BufReader::new(stream);
    let mut line = String::new();
    let mut in_header = true;
    use tokio::io::AsyncBufReadExt;
    while data.read_line(&mut line).await.is_ok_and(|x| x > 0) {
        let text = std::mem::take(&mut line);
        if in_header {
            in_header = text != "\r\n";
            continue;
        }
        let length = usize::from_str_radix(text.trim(), 16).unwrap();
        let mut part = vec![0; length + 2];
        if length == 0 || data.read_exact(&mut part).await.is_err() {
            return;
        }
        let mut playing = shared.lock().unwrap();
        if playing.media != media {
            return;
        }
        playing.bytes.extend(&part[..length]);
    }
}

/// A video that is only a clock. Its sound is made by ffmpeg.
struct PretendVideo {
    clock: Mutex<Clock>,
    news: Mutex<Vec<News>>,
    sender: Mutex<Option<Child>>,
}

struct Clock {
    position: f64,
    speed: f64,
    paused: bool,
    since: Instant,
}

impl Clock {
    fn update(&mut self) -> f64 {
        if !self.paused {
            self.position += self.since.elapsed().as_secs_f64() * self.speed;
        }
        self.since = Instant::now();
        self.position
    }
}

impl PretendVideo {
    fn new() -> Self {
        let clock = Clock { position: 100.0, speed: 1.0, paused: false, since: Instant::now() };
        Self { clock: Mutex::new(clock), news: Mutex::default(), sender: Mutex::default() }
    }

    fn change(&self, change: impl FnOnce(&mut Clock)) {
        let mut clock = self.clock.lock().unwrap();
        clock.update();
        change(&mut clock);
    }
}

impl Drop for PretendVideo {
    fn drop(&mut self) {
        if let Some(mut sender) = self.sender.lock().unwrap().take() {
            _ = sender.kill();
            _ = sender.wait();
        }
    }
}

impl Video for Arc<PretendVideo> {
    async fn look(&self) -> Result<View> {
        let position = Some(self.clock.lock().unwrap().update());
        Ok(View { at: Instant::now(), position, memory: Some((0.0, 1000.0)), duration: None, seeking: false, mark: (0, 0, 1) })
    }

    async fn pause(&self, on: bool) -> Result<()> {
        self.change(|x| x.paused = on);
        Ok(())
    }

    async fn prepare(&self) -> Result<()> {
        Ok(())
    }

    async fn set_speed(&self, speed: f64) -> Result<()> {
        assert!((0.9..1.1).contains(&speed));
        self.change(|x| x.speed = speed);
        Ok(())
    }

    async fn jump(&self, to: f64) -> Result<()> {
        self.change(|x| x.position = to);
        Ok(())
    }

    async fn send_sound(&self, from: f64, target: String) -> Result<f64> {
        // First as a film, and after skipping as a channel.
        let format = if self.sender.lock().unwrap().is_none() { "matroska" } else { "mpegts" };
        let sender = Program::new("ffmpeg")
            .args(["-loglevel", "quiet", "-f", "lavfi", "-i", "testsrc=s=64x64:r=25", "-f", "lavfi", "-i", "sine"])
            .args(["-t", "120", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-f", format, &target])
            .stdin(Stdio::null())
            .spawn()?;
        if let Some(mut old) = self.sender.lock().unwrap().replace(sender) {
            _ = old.kill();
            _ = old.wait();
        }
        // A picture that can be begun with is often earlier.
        Ok(from - 0.6)
    }

    async fn stop_sending(&self) -> Result<()> {
        Ok(())
    }

    fn tell_page(&self, news: &News) {
        self.news.lock().unwrap().push(news.clone());
    }
}

/// Everything together: starting, skipping, pausing on both sides, the volume and stopping.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_picture_in_step() {
    let (address, speaker, say) = start_pretend_speaker("127.0.0.1:0").await;
    let video = Arc::new(PretendVideo::new());
    let (commands, received) = mpsc::unbounded_channel();
    let cast =
        Arc::new(Cast { session: 1, token: CancellationToken::new(), commands: commands.clone(), paused: AtomicBool::new(false) });
    let mut keeper =
        Keeper::connect(video.clone(), cast.clone(), received, from_address(&address.to_string()).unwrap(), "Test".into(), 0.0)
            .await
            .unwrap();
    let start = Arc::new(Mutex::new(0.0));
    let (token, started) = (cast.token.clone(), start.clone());
    let keeping = tokio::spawn(async move {
        tokio::select! {
            _ = token.cancelled() => {}
            result = keeper.keep() => panic!("ended: {result:?}"),
        }
        // Only the keeper knows which moment the sound began with.
        *started.lock().unwrap() = keeper.sound_start().unwrap();
        keeper.end().await;
    });
    let position = || video.clock.lock().unwrap().update();
    let is_paused = || video.clock.lock().unwrap().paused;
    let played = || speaker.lock().unwrap().get_played();
    let orders = |kind: &str| speaker.lock().unwrap().orders.iter().filter(|x| *x == kind).count();

    sleep(Duration::from_secs(6)).await;
    assert!(!is_paused());
    assert_eq!(video.news.lock().unwrap().last().unwrap().phase, Phase::Playing);
    assert_eq!(video.news.lock().unwrap().last().unwrap().volume, Some(40));
    // It paused at about 100, and the sound began 0.8 seconds before that.
    let first_start = position() - played();
    assert!((99.1..99.4).contains(&first_start), "{first_start}");

    // Skipping back twice gives one new sound.
    video.change(|x| x.position -= 10.0);
    sleep(Duration::from_millis(400)).await;
    video.change(|x| x.position -= 10.0);
    sleep(Duration::from_secs(6)).await;
    assert_eq!(orders("LOAD"), 2);
    assert!(!is_paused());

    // Pausing in the app, and playing on the speaker.
    cast.paused.store(true, Ordering::Relaxed);
    commands.send(Command::Pause(true)).unwrap();
    sleep(Duration::from_secs(3)).await;
    assert!(is_paused() && speaker.lock().unwrap().state == "PAUSED");
    {
        let mut speaker = speaker.lock().unwrap();
        speaker.set_going(true);
        say.send(speaker.status(&json!(0))).unwrap();
    }
    commands.send(Command::Volume(55.0)).unwrap();
    sleep(Duration::from_millis(3000)).await;
    assert!(!is_paused() && !cast.paused.load(Ordering::Relaxed));
    assert_eq!(speaker.lock().unwrap().volume, 0.55);

    // Moving the sound half a second later puts the picture ahead of it.
    commands.send(Command::Shift(0.5)).unwrap();
    sleep(Duration::from_secs(5)).await;
    let ahead = position() - played();
    cast.token.cancel();
    keeping.await.unwrap();
    let ahead = ahead - *start.lock().unwrap();
    assert!((ahead - 0.5).abs() < 0.08, "{ahead}");
    assert_eq!(orders("STOP"), 1);
    assert!(!is_paused());
}

#[tokio::test]
async fn says_when_nobody_answers() {
    let (commands, received) = mpsc::unbounded_channel();
    let cast = Arc::new(Cast { session: 1, token: CancellationToken::new(), commands, paused: AtomicBool::new(false) });
    // Nothing listens there.
    let speaker = from_address("127.0.0.1:9").unwrap();
    let video = Arc::new(PretendVideo::new());
    let result = Keeper::connect(video.clone(), cast, received, speaker, String::new(), 0.0).await;
    assert!(result.err().unwrap().to_string().contains("doesn't answer"));
    assert!(!video.clock.lock().unwrap().paused);
}

/// For trying the whole app: add 127.0.0.1:8019 as a speaker. Writes down what it plays, and keeps the sound.
#[ignore = "runs for ten minutes"]
#[tokio::test(flavor = "multi_thread")]
async fn pretend_speaker() {
    let folder = std::env::var("PRETEND_SPEAKER_FOLDER").unwrap();
    let (_, speaker, _) = start_pretend_speaker("127.0.0.1:8019").await;
    let mut before = 0;
    for _ in 0..1200 {
        sleep(Duration::from_millis(500)).await;
        let playing = speaker.lock().unwrap();
        for order in &playing.orders[before..] {
            println!("told: {order}");
        }
        before = playing.orders.len();
        println!("{} {} {:.2} {} bytes", playing.media, playing.state, playing.get_played(), playing.bytes.len());
        std::fs::write(format!("{folder}/sound-{}.mp3", playing.media), &playing.bytes).unwrap();
    }
}
