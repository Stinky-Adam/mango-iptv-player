//! The way into the VPN for everything in the app that uses the internet. If the VPN isn't there, nothing gets out.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::Url;

use super::tunnel::{Tunnel, random};

const MAX_HEAD: usize = 64 << 10;
const PART: usize = 128 << 10;
const HEAD_TIMEOUT: Duration = Duration::from_secs(20);
/// How long to wait for the VPN when it has only just been turned on.
const WAIT_FOR_VPN: Duration = Duration::from_secs(15);
const USER: &str = "mango";

const PORT_FOR_PAGE: u16 = 47_163;
/// What YouTube's player needs. It refuses the addresses of most VPNs, so it always takes the normal connection. The
/// page says so before a video opens, and asks for nothing else from these.
const YOUTUBE: [&str; 10] = [
    "youtube.com",
    "youtube-nocookie.com",
    "googlevideo.com",
    "ytimg.com",
    "ggpht.com",
    "google.com",
    "gstatic.com",
    "googleapis.com",
    "googleusercontent.com",
    "doubleclick.net",
];

/// Returns its address. It has a password, so other programs can't use the VPN through it.
pub fn start() -> Result<String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let password = format!("{:016x}{:016x}", random(), random());
    let expected: Arc<str> = format!("Basic {}", BASE64_STANDARD.encode(format!("{USER}:{password}"))).into();
    tauri::async_runtime::spawn(async move {
        let Ok(listener) = TcpListener::from_std(listener) else {
            return;
        };
        loop {
            match listener.accept().await {
                Ok((client, _)) => {
                    let expected = expected.clone();
                    // Without details in the log, as addresses contain the login.
                    tauri::async_runtime::spawn(async move { _ = serve(client, &expected).await });
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    });
    Ok(format!("http://{USER}:{password}@127.0.0.1:{port}"))
}

/// The way out for the browser part of the app, which can't change its settings while it runs. So this one also works
/// without the VPN, and has no password. Returns its port.
pub fn start_for_page() -> Result<u16> {
    // The same one every time: after a quick restart, the last browser part can still be there for a moment, and
    // Windows doesn't allow a second one with other settings.
    let listener = std::net::TcpListener::bind(("127.0.0.1", PORT_FOR_PAGE))
        .or_else(|_| std::net::TcpListener::bind(("127.0.0.1", 0)))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    tauri::async_runtime::spawn(async move {
        let Ok(listener) = TcpListener::from_std(listener) else {
            return;
        };
        loop {
            match listener.accept().await {
                Ok((client, _)) => _ = tauri::async_runtime::spawn(async move { _ = serve_page(client).await }),
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    });
    Ok(port)
}

async fn serve_page(mut client: TcpStream) -> Result<()> {
    _ = client.set_nodelay(true);
    let (head, rest) = timeout(HEAD_TIMEOUT, read_head(&mut client)).await??;
    let request = Request::parse(&head)?;
    // The Mac version has no YouTube player, so nothing goes around the VPN there.
    if cfg!(not(target_os = "macos")) && is_youtube(request.target) {
        return pass_on(&mut client, None, &request, &rest).await;
    }
    let mut changes = super::watch_changes();
    changes.mark_unchanged();
    if !super::is_off() {
        return serve_through_vpn(client, &request, &rest).await;
    }
    tokio::select! {
        // It has to connect again, through the VPN.
        _ = changes.changed() => Ok(()),
        result = pass_on(&mut client, None, &request, &rest) => result,
    }
}

/// Only over https, so for the target of a CONNECT.
fn is_youtube(target: &str) -> bool {
    let Some(host) = target.strip_suffix(":443") else {
        return false;
    };
    YOUTUBE.iter().any(|x| host.strip_suffix(x).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
}

async fn serve(mut client: TcpStream, expected: &str) -> Result<()> {
    _ = client.set_nodelay(true);
    let (head, rest) = timeout(HEAD_TIMEOUT, read_head(&mut client)).await??;
    let request = Request::parse(&head)?;
    if request.get("proxy-authorization") != Some(expected) {
        return refuse(&mut client, "407 Proxy Authentication Required", "Proxy-Authenticate: Basic realm=\"MangoIPTV\"\r\n").await;
    }
    serve_through_vpn(client, &request, &rest).await
}

async fn serve_through_vpn(mut client: TcpStream, request: &Request<'_>, rest: &[u8]) -> Result<()> {
    let Some(tunnel) = super::get_tunnel() else {
        return refuse(&mut client, "503 VPN Not Connected", "").await;
    };
    if !tunnel.wait(WAIT_FOR_VPN).await {
        return refuse(&mut client, "503 VPN Not Connected", "").await;
    }
    tokio::select! {
        _ = tunnel.stopped() => Ok(()),
        result = pass_on(&mut client, Some(&tunnel), request, rest) => result,
    }
}

/// Without a tunnel it takes the normal connection.
async fn pass_on(client: &mut TcpStream, tunnel: Option<&Tunnel>, request: &Request<'_>, rest: &[u8]) -> Result<()> {
    let connect = request.method.eq_ignore_ascii_case("CONNECT");
    let (host, port, path) = if connect { request.get_address()? } else { request.get_page()? };
    let server: Result<Box<dyn Server>> = match tunnel {
        Some(tunnel) => tunnel.connect(&host, port).await.map(|x| Box::new(x) as _),
        None => TcpStream::connect((host.trim_matches(['[', ']']), port)).await.map(|x| Box::new(x) as _).map_err(Into::into),
    };
    let Ok(mut server) = server else {
        return refuse(client, "502 Bad Gateway", "").await;
    };
    if connect {
        client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await?;
        server.write_all(rest).await?;
    } else {
        let mut head = format!("{} {path} HTTP/1.1\r\n", request.method);
        head += &keep_headers(&request.headers);
        server.write_all(head.as_bytes()).await?;
        server.write_all(rest).await?;
    }
    let (mut from_client, mut to_client) = client.split();
    let (mut from_server, mut to_server) = tokio::io::split(server);
    // As soon as either side is done, so the provider doesn't count a stream that nobody watches.
    tokio::select! {
        result = copy(&mut from_client, &mut to_server) => result,
        result = answer(&mut from_server, &mut to_client, !connect) => result,
    }
}

trait Server: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Server for T {}

async fn answer(
    server: &mut (impl AsyncRead + Unpin),
    client: &mut (impl AsyncWrite + Unpin),
    with_head: bool,
) -> Result<()> {
    if with_head {
        // One request per connection, so the next one is looked at too.
        let (head, rest) = read_head(server).await?;
        let (first, headers) = split_head(&head)?;
        client.write_all(format!("{first}\r\n{}", keep_headers(&headers)).as_bytes()).await?;
        client.write_all(&rest).await?;
    }
    copy(server, client).await
}

async fn copy(from: &mut (impl AsyncRead + Unpin), to: &mut (impl AsyncWrite + Unpin)) -> Result<()> {
    let mut part = vec![0; PART];
    loop {
        let size = from.read(&mut part).await?;
        if size == 0 {
            return Ok(to.shutdown().await?);
        }
        to.write_all(&part[..size]).await?;
    }
}

async fn refuse(client: &mut TcpStream, status: &str, headers: &str) -> Result<()> {
    let answer = format!("HTTP/1.1 {status}\r\n{headers}Content-Length: 0\r\nConnection: close\r\n\r\n");
    client.write_all(answer.as_bytes()).await?;
    Ok(client.shutdown().await?)
}

/// The head, and what came along with it.
async fn read_head(from: &mut (impl AsyncRead + Unpin)) -> Result<(String, Vec<u8>)> {
    let mut data = Vec::with_capacity(4096);
    loop {
        if from.read_buf(&mut data).await? == 0 {
            bail!("closed too early");
        }
        if let Some(end) = data.windows(4).position(|x| x == b"\r\n\r\n") {
            let rest = data.split_off(end + 4);
            data.truncate(end);
            return Ok((String::from_utf8_lossy(&data).into_owned(), rest));
        }
        if data.len() > MAX_HEAD {
            bail!("too long");
        }
    }
}

type Headers<'a> = Vec<(&'a str, &'a str)>;

fn split_head(head: &str) -> Result<(&str, Headers<'_>)> {
    let mut lines = head.split("\r\n");
    let first = lines.next().filter(|x| !x.is_empty()).context("empty")?;
    Ok((first, lines.filter_map(|x| x.split_once(':')).map(|(name, value)| (name.trim(), value.trim())).collect()))
}

/// All but those that are about the connection itself.
fn keep_headers(headers: &Headers) -> String {
    let mut text = String::new();
    for (name, value) in headers {
        let lower = name.to_ascii_lowercase();
        if !lower.starts_with("proxy-") && lower != "connection" && lower != "keep-alive" {
            text += &format!("{name}: {value}\r\n");
        }
    }
    text + "Connection: close\r\n\r\n"
}

struct Request<'a> {
    method: &'a str,
    target: &'a str,
    headers: Headers<'a>,
}

impl<'a> Request<'a> {
    fn parse(head: &'a str) -> Result<Self> {
        let (first, headers) = split_head(head)?;
        let mut parts = first.split(' ');
        let method = parts.next().context("no method")?;
        let target = parts.next().context("no address")?;
        Ok(Self { method, target, headers })
    }

    fn get(&self, name: &str) -> Option<&'a str> {
        self.headers.iter().find(|x| x.0.eq_ignore_ascii_case(name)).map(|x| x.1)
    }

    fn get_address(&self) -> Result<(String, u16, String)> {
        let (host, port) = self.target.rsplit_once(':').context("no port")?;
        Ok((host.to_string(), port.parse()?, String::new()))
    }

    fn get_page(&self) -> Result<(String, u16, String)> {
        let url = Url::parse(self.target)?;
        if url.scheme() != "http" {
            bail!("not possible");
        }
        let host = url.host_str().context("no host")?.to_string();
        Ok((host, url.port().unwrap_or(80), url[url::Position::BeforePath..url::Position::AfterQuery].to_string()))
    }
}

#[cfg(test)]
mod test_proxy {
    use super::*;

    #[test]
    fn only_youtube_goes_around_the_vpn() {
        for target in ["youtube.com:443", "www.youtube.com:443", "rr3---sn-5hne6n6l.googlevideo.com:443"] {
            assert!(is_youtube(target), "{target}");
        }
        for target in ["notyoutube.com:443", "youtube.com.a.test:443", "youtube.com:80", "a.test:443", "http://youtube.com/"] {
            assert!(!is_youtube(target), "{target}");
        }
    }

    #[test]
    fn test_requests() {
        let head = "GET http://a.test:8080/live/1.ts?x=1 HTTP/1.1\r\nHost: a.test:8080\r\nProxy-Authorization: Basic x\r\nConnection: keep-alive";
        let request = Request::parse(head).unwrap();
        assert_eq!(request.get("proxy-authorization"), Some("Basic x"));
        assert_eq!(request.get_page().unwrap(), ("a.test".to_string(), 8080, "/live/1.ts?x=1".to_string()));
        assert_eq!(keep_headers(&request.headers), "Host: a.test:8080\r\nConnection: close\r\n\r\n");
        let request = Request::parse("CONNECT [::1]:443 HTTP/1.1").unwrap();
        assert_eq!(request.get_address().unwrap().0, "[::1]");
        assert!(Request::parse("GET ftp://a.test/ HTTP/1.1").unwrap().get_page().is_err());
    }
}
