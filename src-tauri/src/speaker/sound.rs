//! Takes the sound out of the player's memory and gives it to the speaker, which fetches it from this PC.
//!
//! The provider isn't involved: it's the same stream as the picture's. The player sends what it has in
//! memory and whatever arrives later to a local address, ffmpeg turns the sound into MP3, and a small
//! web server passes that on.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::matroska::{Beginning, Reader};
use crate::utils::get_bin;

/// The player has it in memory already, so it's quick.
const BEGIN_TIMEOUT: Duration = Duration::from_secs(10);
/// More than this without any sound means there is none.
const MAX_BEGINNING: usize = 64 << 20;
/// Sound that seems to begin further before the first picture than this lost some of its pictures.
const MAX_BEFORE: f64 = 0.08;
/// Half of a usual piece of sound, of which the first is the one that plays during the first picture.
const HALF_PIECE: f64 = 0.012;
/// MP3s begin with this much silence: 1105 of the 48000 samples in a second.
const MP3_DELAY: f64 = 0.023;
/// Speakers sometimes ask for the beginning again.
const KEPT: u64 = 4 << 20;
/// How much is read at once.
const PART: usize = 256 << 10;
const MAX_REQUEST: usize = 16 << 10;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
pub const KIND: &str = "audio/mpeg";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What the speaker gets.
#[derive(Default)]
struct Data {
    chunks: VecDeque<Bytes>,
    /// How much was before the first of the chunks.
    dropped: u64,
}

struct Track {
    path: String,
    data: Mutex<Data>,
    /// How much there is, and whether that's all.
    available: watch::Sender<(u64, bool)>,
    requested: AtomicBool,
}

impl Track {
    fn new() -> Self {
        Self {
            // Nobody else on the network can guess it.
            path: format!("/{}.mp3", create_secret()),
            data: Mutex::default(),
            available: watch::Sender::new((0, false)),
            requested: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, chunk: Bytes) {
        let length = chunk.len() as u64;
        self.lock().chunks.push_back(chunk);
        self.available.send_modify(|x| x.0 += length);
    }

    fn finish(&self) {
        self.available.send_modify(|x| x.1 = true);
    }

    /// The part that starts there. Forgets what the speaker has long had.
    fn get(&self, from: u64) -> Option<Bytes> {
        let mut data = self.lock();
        while let Some(length) = data.chunks.front().map(|x| x.len() as u64)
            && data.dropped + length + KEPT < from
        {
            data.chunks.pop_front();
            data.dropped += length;
        }
        let mut at = data.dropped;
        for chunk in &data.chunks {
            let end = at + chunk.len() as u64;
            if (at..end).contains(&from) {
                return Some(chunk.slice((from - at) as usize..));
            }
            at = end;
        }
        None
    }
}

pub fn create_secret() -> String {
    let mut secret = [0; 16];
    aws_lc_rs::rand::fill(&mut secret).expect("random numbers");
    secret.iter().map(|x| format!("{x:02x}")).collect()
}

/// Sound from one moment on. Stops when dropped.
pub struct Sound {
    /// The moment it begins with, on the player's clock.
    pub start: f64,
    pub path: String,
    track: Arc<Track>,
    _converter: Child,
    _tasks: Vec<Task>,
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.track.finish();
    }
}

impl Sound {
    /// `send` tells the player to start sending to an address, to which it adds the kind of file. It returns the moment it begins with, which
    /// is a bit before `from` as pictures can't start just anywhere.
    pub async fn begin(from: f64, send: impl AsyncFnOnce(String) -> Result<f64>) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let target = format!("tcp://{}/sound", listener.local_addr()?);
        // Reads all the time, as the player waits whenever nobody takes what it sends.
        let (found, beginning) = oneshot::channel();
        let (add, parts) = mpsc::unbounded_channel();
        let receive = Task(tokio::spawn(async move { _ = receive(listener, found, add).await }));
        let both = async { tokio::try_join!(send(target), async { beginning.await.context("There is no sound in it") }) };
        let (first, (found, format)) = timeout(BEGIN_TIMEOUT, both).await.context("The player sent no sound")??;
        let before = found.first - found.sound;
        let start = first - if (-MAX_BEFORE..=MAX_BEFORE).contains(&before) { before } else { HALF_PIECE };
        let skipped = (from - start).max(0.0);

        let track = Arc::new(Track::new());
        let (converter, mut tasks) = convert(parts, format, skipped, track.clone())?;
        tasks.push(receive);
        Ok(Self { start: start + skipped - MP3_DELAY, path: track.path.clone(), track, _converter: converter, _tasks: tasks })
    }

    pub fn was_requested(&self) -> bool {
        self.track.requested.load(Ordering::Relaxed)
    }
}

/// Stops when dropped.
struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Takes what the player sends and passes on the sound. There is no limit to how much of that can wait: when the player
/// has to wait, its picture stops too.
async fn receive(listener: TcpListener, found: oneshot::Sender<(Beginning, &'static str)>, add: mpsc::UnboundedSender<Bytes>) -> Result<()> {
    let (mut stream, _) = listener.accept().await?;
    let (mut part, mut reader, mut received) = (vec![0; PART], Reader::new(), 0);
    let mut found = Some(found);
    loop {
        let length = stream.read(&mut part).await?;
        received += length;
        reader.read(&part[..length]);
        if let Some(beginning) = reader.get_beginning()
            && let Some(found) = found.take()
        {
            _ = found.send((beginning, reader.get_format()));
        }
        if length == 0 || (found.is_some() && received > MAX_BEGINNING) {
            return Ok(());
        }
        add.send(reader.take_kept().into())?;
    }
}

fn convert(mut parts: mpsc::UnboundedReceiver<Bytes>, format: &str, skipped: f64, track: Arc<Track>) -> Result<(Child, Vec<Task>)> {
    // Fills gaps with silence, so the sound stays in step with the picture.
    let filter = format!(
        "asetpts=PTS-STARTPTS,aresample=48000:async=1000:first_pts=0,atrim=start={skipped:.3},asetpts=PTS-STARTPTS"
    );
    let mut command = Command::new(get_bin("ffmpeg"));
    command
        .args(["-hide_banner", "-loglevel", "quiet", "-nostats"])
        .args(["-analyzeduration", "500000", "-f", format, "-i", "pipe:0"])
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-af", &filter, "-ac", "2"])
        .args(["-c:a", "libmp3lame", "-b:a", "192k", "-write_xing", "0", "-id3v2_version", "0"])
        .args(["-flush_packets", "1", "-f", "mp3", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let mut converter = command.spawn().context("ffmpeg, which converts the sound, didn't start")?;
    let mut input = converter.stdin.take().context("no input")?;
    let mut output = converter.stdout.take().context("no output")?;

    let pass_on = tokio::spawn(async move {
        while let Some(part) = parts.recv().await {
            if input.write_all(&part).await.is_err() {
                break;
            }
        }
    });
    let keep = tokio::spawn(async move {
        let mut part = vec![0; 16 << 10];
        while let Ok(length) = output.read(&mut part).await {
            if length == 0 {
                break;
            }
            track.add(Bytes::copy_from_slice(&part[..length]));
        }
        track.finish();
    });
    Ok((converter, vec![Task(pass_on), Task(keep)]))
}

/// Where the speaker fetches the sound.
pub struct Server {
    address: SocketAddr,
    current: Arc<Mutex<Option<Arc<Track>>>>,
    task: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
        self.offer(None);
    }
}

impl Server {
    /// Only on the address that the speaker knows this PC by.
    pub async fn start(local: IpAddr) -> Result<Self> {
        let listener = TcpListener::bind((local, 0)).await.context("The sound can't be offered to the network")?;
        let address = listener.local_addr()?;
        let current = Arc::new(Mutex::new(None::<Arc<Track>>));
        let offered = current.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let offered = offered.clone();
                tokio::spawn(async move { _ = answer(stream, &offered).await });
            }
        });
        Ok(Self { address, current, task })
    }

    pub fn offer(&self, sound: Option<&Sound>) {
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = sound.map(|x| x.track.clone());
    }

    pub fn get_url(&self, sound: &Sound) -> String {
        format!("http://{}{}", self.address, sound.path)
    }
}

async fn answer(mut stream: TcpStream, offered: &Mutex<Option<Arc<Track>>>) -> Result<()> {
    let mut request = Vec::new();
    let whole = async {
        while !request.windows(4).any(|x| x == b"\r\n\r\n") {
            if stream.read_buf(&mut request).await? == 0 || request.len() > MAX_REQUEST {
                bail!("Not a request");
            }
        }
        Ok(())
    };
    timeout(REQUEST_TIMEOUT, whole).await??;
    let request = String::from_utf8_lossy(&request);
    let mut words = request.split_whitespace();
    let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let track = offered.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let Some(track) = track.filter(|x| x.path == path && (method == "GET" || method == "HEAD")) else {
        stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
        return Ok(());
    };
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {KIND}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\n\
        Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes()).await?;
    if method == "HEAD" {
        return Ok(());
    }
    track.requested.store(true, Ordering::Relaxed);
    let mut available = track.available.subscribe();
    let mut sent = 0;
    loop {
        let (length, finished) = *available.borrow_and_update();
        if sent < length {
            // Nothing when it asks for the beginning much later. Then it gets a new address.
            let part = track.get(sent).context("Gone")?;
            stream.write_all(format!("{:x}\r\n", part.len()).as_bytes()).await?;
            stream.write_all(&part).await?;
            stream.write_all(b"\r\n").await?;
            sent += part.len() as u64;
        } else if finished {
            stream.write_all(b"0\r\n\r\n").await?;
            stream.shutdown().await?;
            return Ok(());
        } else {
            available.changed().await?;
        }
    }
}

#[cfg(test)]
mod test_sound {
    use super::*;

    #[test]
    fn forgets_what_was_sent_long_ago() {
        let track = Track::new();
        for _ in 0..8 {
            track.add(Bytes::from(vec![1; 1 << 20]));
        }
        assert_eq!(track.get(0).unwrap().len(), 1 << 20);
        assert_eq!(track.get((7 << 20) + 5).unwrap().len(), (1 << 20) - 5);
        assert!(track.get(0).is_none());
        assert!(track.get(8 << 20).is_none());
    }

    #[test]
    fn addresses_differ() {
        assert_ne!(Track::new().path, Track::new().path);
    }
}
