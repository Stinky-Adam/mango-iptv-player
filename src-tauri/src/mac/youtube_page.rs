//! A small page with YouTube's player in it, from an address on this Mac. YouTube only plays when it's told which website shows
//! the video, and a page inside a Mac app can't say that by itself (error 153). On Windows it can.

use std::{sync::OnceLock, time::Duration};

use anyhow::{Context, Result, bail};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

use crate::youtube::is_id;

/// Another one when this is taken. YouTube keeps the choices somebody makes in its player per address.
const PORT: u16 = 47_164;
const TIME_LIMIT: Duration = Duration::from_secs(10);
const MAX_HEAD: usize = 16 << 10;

static ADDRESS: OnceLock<String> = OnceLock::new();

/// Where the player of this video is.
pub async fn get_address(id: &str) -> Result<String> {
    if ADDRESS.get().is_none() {
        let listener = match TcpListener::bind(("127.0.0.1", PORT)).await {
            Ok(x) => x,
            Err(_) => TcpListener::bind(("127.0.0.1", 0)).await.context("YouTube's player can't be opened")?,
        };
        let address = format!("http://{}", listener.local_addr()?);
        if ADDRESS.set(address).is_ok() {
            tauri::async_runtime::spawn(serve(listener));
        }
    }
    Ok(format!("{}/{id}", ADDRESS.get().context("no address")?))
}

async fn serve(listener: TcpListener) {
    loop {
        match listener.accept().await {
            Ok((client, _)) => {
                tauri::async_runtime::spawn(timeout(TIME_LIMIT, answer(client)));
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

async fn answer(mut client: TcpStream) -> Result<()> {
    let mut head = Vec::new();
    while !head.windows(4).any(|x| x == b"\r\n\r\n") {
        if client.read_buf(&mut head).await? == 0 || head.len() > MAX_HEAD {
            bail!("not a request");
        }
    }
    let head = String::from_utf8_lossy(&head);
    let (status, page) = match get_page(&head) {
        Some(page) => ("200 OK", page),
        None => ("404 Not Found", String::new()),
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
        Referrer-Policy: strict-origin-when-cross-origin\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    client.write_all(answer.as_bytes()).await?;
    Ok(client.shutdown().await?)
}

fn get_page(head: &str) -> Option<String> {
    let target = head.strip_prefix("GET /")?.split(' ').next()?;
    #[cfg(debug_assertions)]
    if let Some(news) = target.strip_prefix("news/") {
        println!("[youtube] {}", news.chars().take(200).collect::<String>());
        return Some(String::new());
    }
    let (id, options) = target.split_once('?').unwrap_or((target, ""));
    if !is_id(id) {
        return None;
    }
    // The third and fourth video of Multiview start without sound.
    let mute = if options.split('&').any(|x| x == "mute=1") { "&amp;mute=1" } else { "" };
    Some(format!(
        r#"<!doctype html><meta charset="utf-8"><title>YouTube</title>
<style>html,body{{height:100%;margin:0;overflow:hidden;background:black}}iframe{{display:block;width:100%;height:100%;border:0}}</style>
<iframe src="https://www.youtube.com/embed/{id}?autoplay=1&amp;playsinline=1&amp;rel=0{mute}{EXTRA}" title="YouTube"
allow="autoplay; encrypted-media; fullscreen; picture-in-picture" referrerpolicy="strict-origin-when-cross-origin"></iframe>{PASS_ON}{NEWS}"#
    ))
}

/// Runs in every page inside the window. A Mac would give YouTube's full screen a window of its own, which stays white next to the
/// app's. So YouTube only thinks it's full screen: the app then lets it fill the window (youtube-player.component.ts).
pub const FULL_SCREEN: &str = r#"
if (location.hostname === "www.youtube.com" && window !== top) {
  let filling = null;
  const change = (element) => {
    if (filling === element) return;
    filling = element;
    parent.postMessage({ youtubeFills: element !== null }, "*");
    for (const name of ["fullscreenchange", "webkitfullscreenchange"]) document.dispatchEvent(new Event(name));
  };
  const enter = function () {
    change(this);
    return Promise.resolve();
  };
  const leave = () => {
    change(null);
    return Promise.resolve();
  };
  for (const name of ["requestFullscreen", "webkitRequestFullscreen", "webkitRequestFullScreen"]) Element.prototype[name] = enter;
  for (const name of ["exitFullscreen", "webkitExitFullscreen", "webkitCancelFullScreen"]) Document.prototype[name] = leave;
  const answer = (name, get) => Object.defineProperty(Document.prototype, name, { get, configurable: true });
  for (const name of ["fullscreenElement", "webkitFullscreenElement", "webkitCurrentFullScreenElement"]) answer(name, () => filling);
  for (const name of ["fullscreenEnabled", "webkitFullscreenEnabled"]) answer(name, () => true);
  answer("webkitIsFullScreen", () => filling !== null);
  addEventListener("keydown", (event) => event.key === "Escape" && change(null), true);
  addEventListener("message", (event) => event.source === parent && event.data === "leave-full-screen" && change(null));
}
"#;

/// Passes that on, as this page is in between.
const PASS_ON: &str = r#"<script>
addEventListener("message", (event) => {
  const player = document.querySelector("iframe").contentWindow;
  if (event.source === player && typeof event.data?.youtubeFills === "boolean") parent.postMessage(event.data, "*");
  if (event.source === parent && event.data === "leave-full-screen") player.postMessage(event.data, "https://www.youtube.com");
});
</script>"#;

/// Development builds tell in which quality it plays.
const EXTRA: &str = if cfg!(debug_assertions) { "&amp;enablejsapi=1" } else { "" };
const NEWS: &str = if cfg!(debug_assertions) {
    r#"<script>
const frame = document.querySelector("iframe"), known = {};
setInterval(() => frame.contentWindow.postMessage('{"event":"listening","id":1,"channel":"widget"}', "https://www.youtube.com"), 1000);
addEventListener("message", (e) => {
  if (e.source !== frame.contentWindow) return;
  try { Object.assign(known, JSON.parse(e.data).info); } catch {}
});
setInterval(() => fetch("/news/" + ["playerState", "playbackQuality", "currentTime", "muted", "volume"].map((x) => x + "=" + known[x]).join(",")), 5000);
</script>"#
} else {
    ""
};

#[cfg(test)]
mod test_youtube_page {
    use super::*;

    #[tokio::test]
    async fn shows_only_videos() {
        let address = get_address("dQw4w9WgXcQ").await.unwrap();
        assert!(address.starts_with("http://127.0.0.1:"));
        let page = reqwest::get(&address).await.unwrap().text().await.unwrap();
        assert!(page.contains("https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1"));
        assert!(!page.contains("mute=1"));
        let silent = reqwest::get(format!("{address}?autoplay=1&rel=0&mute=1")).await.unwrap().text().await.unwrap();
        assert!(silent.contains("rel=0&amp;mute=1"));
        let wrong = reqwest::get(address.replace("dQw4w9WgXcQ", "%22%3E%3Cscript%3E")).await.unwrap();
        assert_eq!(wrong.status(), 404);
    }
}
