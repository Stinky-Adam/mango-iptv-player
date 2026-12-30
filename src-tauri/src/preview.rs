//! Small pictures above the timeline of films and episodes, of the moment under the mouse.
//!
//! The player only has what is around the place it plays, so this reads the rest itself, in blocks. The provider may count that as
//! a stream, so it only happens when there is one to spare. ffmpeg gets the blocks from a small web server that only this PC can
//! reach. It would take 3 seconds for a picture by itself, as it connects again for every part. The blocks go over one connection,
//! and those with the list of moments are kept.

use std::{process::Stdio, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use bytes::Bytes;
use reqwest::{Client, StatusCode, header::RANGE};
use tauri::{AppHandle, Manager};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::Mutex,
    task::JoinSet,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
    downloads, speaker, sql,
    types::{AppState, Channel},
    utils::{self, DOWNLOAD_KEY, get_bin},
    vpn,
};

const TIMEOUT: Duration = Duration::from_secs(8);
const BLOCK: u64 = 512 << 10;
const MAX_BLOCKS: usize = 24;
const MAX_REQUEST: usize = 8 << 10;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// As an address with the picture in it. Nothing when there is no stream to spare.
pub async fn get(app: &AppHandle, channel: Channel, seconds: f64) -> Result<Option<String>> {
    /// The last one, with its address and the VPN's. Held while there is work, so there's never more than one stream.
    /// shortcut: up to 12 MB stays in memory until the next film, close it with the player if that ever matters.
    static OPEN: Mutex<Option<(String, Option<String>, Served)>> = Mutex::const_new(None);
    let mut open = OPEN.lock().await;
    let url = channel.url.context("This one has no address")?;
    // A recording or download is a file on this computer.
    let Some(source_id) = channel.source_id else {
        return take(&url, seconds).await.map(Some);
    };
    let source = sql::get_source_from_id(source_id)?;
    // Like a download, so it makes room for everything else.
    let key = format!("{DOWNLOAD_KEY}preview");
    let token = CancellationToken::new();
    if !downloads::reserve(app, &source, &key, &token).await {
        return Ok(None);
    }
    let work = async {
        let proxy = vpn::get_proxy()?;
        if !open.as_ref().is_some_and(|x| x.0 == url && x.1 == proxy) {
            let headers = channel.id.map(sql::get_channel_headers_by_id).transpose()?.flatten();
            let client = downloads::get_client(headers.as_ref(), &source)?;
            *open = Some((url.clone(), proxy, Served::start(client, url).await?));
        }
        take(&open.as_ref().context("It was just opened")?.2.address, seconds).await.map(Some)
    };
    let result = tokio::select! {
        _ = token.cancelled() => Ok(None),
        picture = work => picture,
    };
    _ = utils::remove_from_play_stop(app.state::<Mutex<AppState>>(), &source_id, &key).await;
    result
}

/// The nearest whole picture before that moment, as the ones in between need everything since then.
async fn take(address: &str, seconds: f64) -> Result<String> {
    let moment = format!("{seconds:.1}");
    // In two steps: ffmpeg otherwise reads on until the next whole pictures before it gives this one, often 5 MB.
    let find = ["-noaccurate_seek", "-analyzeduration", "0", "-probesize", "500000", "-ss", &moment, "-i", address];
    let frame = run(&[&find[..], &["-map", "0:v:0", "-c", "copy", "-frames:v", "1", "-f", "nut", "pipe:1"]].concat(), &[]).await?;
    let picture = run(&["-i", "pipe:0", "-frames:v", "1", "-vf", "scale=320:-2", "-q:v", "5", "-f", "mjpeg", "pipe:1"], &frame).await?;
    Ok(format!("data:image/jpeg;base64,{}", BASE64_STANDARD.encode(picture)))
}

/// Gives what comes out of ffmpeg.
async fn run(args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let mut command = Command::new(get_bin("ffmpeg"));
    command
        .args(["-hide_banner", "-loglevel", "quiet"])
        .args(args)
        .env_remove("http_proxy")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let work = async {
        let mut ffmpeg = command.spawn().context("ffmpeg can't be started")?;
        // It may have stopped already. Then nothing comes out.
        _ = ffmpeg.stdin.take().context("ffmpeg takes no input")?.write_all(input).await;
        anyhow::Ok(ffmpeg.wait_with_output().await?.stdout)
    };
    let output = timeout(TIMEOUT, work).await??;
    if output.is_empty() {
        bail!("There is no picture of that moment");
    }
    Ok(output)
}

/// A video of the provider, at an address on this PC. Stops when dropped.
struct Served {
    address: String,
    _server: JoinSet<()>,
}

impl Served {
    async fn start(client: Client, url: String) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        // Nothing else on this PC can guess it.
        let path = format!("/{}", speaker::sound::create_secret());
        let address = format!("http://{}{path}", listener.local_addr()?);
        let video = Arc::new(Video { client, url, path, state: Mutex::default() });
        let mut server = JoinSet::new();
        server.spawn(async move {
            let mut answers = JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                let video = video.clone();
                answers.spawn(async move { video.answer(stream).await });
                while answers.try_join_next().is_some() {}
            }
        });
        Ok(Self { address, _server: server })
    }
}

struct Video {
    client: Client,
    url: String,
    path: String,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Where the provider sent us to, which saves asking it again.
    moved_to: Option<reqwest::Url>,
    size: u64,
    /// By place in the file. The one used last is at the end.
    blocks: Vec<(u64, Bytes)>,
}

impl Video {
    async fn answer(&self, mut stream: TcpStream) -> Result<()> {
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            ensure!(request.len() < MAX_REQUEST && stream.read_buf(&mut request).await? > 0);
        }
        let Some(from) = read_request(&String::from_utf8_lossy(&request), &self.path) else {
            return Ok(stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?);
        };
        let (mut at, mut block, size) = self.get(from).await.map(|(block, size)| (from, block, size))?;
        let head = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{size}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
            size - 1,
            size - from
        );
        stream.write_all(head.as_bytes()).await?;
        loop {
            // Fails as soon as ffmpeg has enough.
            stream.write_all(&block).await?;
            at += block.len() as u64;
            if at >= size {
                return Ok(());
            }
            block = self.get(at).await?.0;
        }
    }

    /// What there is from that place to the end of its block, and how large the whole video is.
    async fn get(&self, from: u64) -> Result<(Bytes, u64)> {
        let start = from / BLOCK * BLOCK;
        // Kept meanwhile, so there is one request at a time.
        let mut state = self.state.lock().await;
        let known = state.blocks.iter().position(|x| x.0 == start).map(|place| state.blocks.remove(place).1);
        let block = match known {
            Some(block) => block,
            None => self.fetch(&mut state, start).await?,
        };
        if state.blocks.len() >= MAX_BLOCKS {
            state.blocks.remove(0);
        }
        state.blocks.push((start, block.clone()));
        let skipped = (from - start) as usize;
        ensure!(skipped < block.len(), "That is past the end");
        Ok((block.slice(skipped..), state.size))
    }

    async fn fetch(&self, state: &mut State, start: u64) -> Result<Bytes> {
        loop {
            let moved = state.moved_to.take();
            let again = moved.is_some();
            let address = moved.map_or_else(|| reqwest::Url::parse(&self.url), Ok)?;
            let range = format!("bytes={start}-{}", start + BLOCK - 1);
            let answer = self.client.get(address).header(RANGE, range).send().await.map_err(|e| e.without_url());
            match answer {
                Ok(answer) if answer.status() == StatusCode::PARTIAL_CONTENT => {
                    let (at, size) = downloads::get_range(&answer).context("It doesn't say which part this is")?;
                    ensure!(at == start, "This is another part");
                    state.size = size.context("It isn't known how large it is")?;
                    let moved_to = answer.url().clone();
                    let block = answer.bytes().await.map_err(|e| e.without_url())?;
                    ensure!(block.len() as u64 == BLOCK.min(state.size - start), "A part is missing");
                    state.moved_to = Some(moved_to);
                    return Ok(block);
                }
                // That address may only work for a while.
                _ if again => {}
                Ok(answer) => bail!("The provider answered {}", answer.status()),
                Err(e) => return Err(e.into()),
            }
        }
    }
}

/// From where ffmpeg wants it. Nothing when it's for something else.
fn read_request(request: &str, path: &str) -> Option<u64> {
    let mut lines = request.lines();
    if lines.next()?.strip_prefix("GET ")?.split(' ').next()? != path {
        return None;
    }
    let range = lines.find_map(|x| x.split_once(':').filter(|x| x.0.eq_ignore_ascii_case("range")));
    range.map_or(Some(0), |x| x.1.trim().strip_prefix("bytes=")?.split('-').next()?.parse().ok())
}

#[cfg(test)]
mod test_preview {
    use super::*;

    #[test]
    fn reads_what_ffmpeg_asks() {
        assert_eq!(read_request("GET /abc HTTP/1.1\r\nRange: bytes=0-\r\n\r\n", "/abc"), Some(0));
        assert_eq!(read_request("GET /abc HTTP/1.1\r\nHost: x:1\r\nrange: bytes=700-\r\n\r\n", "/abc"), Some(700));
        assert_eq!(read_request("GET /abc HTTP/1.1\r\n\r\n", "/abc"), Some(0));
        assert_eq!(read_request("GET /other HTTP/1.1\r\n\r\n", "/abc"), None);
    }

    /// Gives every part of a video of 1.2 blocks, from a provider that sends it on to another address.
    #[tokio::test]
    async fn passes_on_every_part() {
        let whole: Arc<Vec<u8>> = Arc::new((0..BLOCK as usize * 6 / 5).map(|x| (x / 7) as u8).collect());
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("http://{}/first", listener.local_addr().unwrap());
        let (given, asked) = (whole.clone(), Arc::new(Mutex::new(Vec::new())));
        let log = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    stream.read_buf(&mut request).await.unwrap();
                }
                let request = String::from_utf8(request).unwrap();
                let path = request.split(' ').nth(1).unwrap().to_string();
                log.lock().await.push(path.clone());
                if path == "/first" {
                    stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /moved\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
                    continue;
                }
                let from = read_request(&request, "/moved").unwrap() as usize;
                let part = &given[from..given.len().min(from + BLOCK as usize)];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    from + part.len() - 1, given.len(), part.len()
                );
                stream.write_all(head.as_bytes()).await.unwrap();
                stream.write_all(part).await.unwrap();
            }
        });
        let served = Served::start(Client::new(), url).await.unwrap();
        for from in [0, 1000, BLOCK as usize - 1, BLOCK as usize, whole.len() - 1] {
            let answer = Client::new().get(&served.address).header(RANGE, format!("bytes={from}-")).send().await.unwrap();
            assert_eq!(answer.status(), StatusCode::PARTIAL_CONTENT);
            assert!(answer.bytes().await.unwrap() == whole[from..]);
        }
        // Both blocks were only fetched once, and the second one from the new address.
        assert_eq!(*asked.lock().await, ["/first", "/moved", "/moved"]);
    }
}
