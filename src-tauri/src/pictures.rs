//! Logos and covers for the page while the VPN is on, as the page itself would go around it.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use reqwest::Client;
use tauri::http::{Request, Response, header};
use url::Url;

use crate::{utils::get_memory, vpn};

const TIMEOUT: Duration = Duration::from_secs(20);
/// How long pictures stay on their way while the VPN isn't connected.
const WAIT_FOR_VPN: Duration = Duration::from_secs(5 * 60);
const MAX_SIZE: usize = 20 << 20;
/// Of the latest pictures together, so scrolling back is instant. Less on PCs with under 16 GB of memory.
const MAX_KEPT: u64 = 100 << 20;
const KEPT_SHARE: u64 = 160;

#[derive(Clone)]
struct Picture {
    address: String,
    kind: String,
    data: Vec<u8>,
}

static KEPT: Mutex<VecDeque<Picture>> = Mutex::new(VecDeque::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The address of the picture is the path. A picture that isn't there is simply left out by the page.
pub async fn answer(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    #[cfg(debug_assertions)]
    let started = Instant::now();
    let picture = get(request.uri().path()).await;
    #[cfg(debug_assertions)]
    if let Err(e) = &picture {
        // Without the address.
        println!("[picture problem] after {} ms: {}", started.elapsed().as_millis(), describe(e));
    }
    let response = match &picture {
        Ok(picture) => Response::builder()
            .header(header::CONTENT_TYPE, &picture.kind)
            .header(header::CACHE_CONTROL, "max-age=86400"),
        Err(_) => Response::builder().status(404),
    };
    response.body(picture.map(|x| x.data).unwrap_or_default()).unwrap_or_default()
}

#[cfg(debug_assertions)]
fn describe(error: &anyhow::Error) -> String {
    let Some(e) = error.downcast_ref::<reqwest::Error>() else {
        return error.to_string();
    };
    let mut text = format!("status {:?}, timeout {}", e.status(), e.is_timeout());
    let mut source = std::error::Error::source(e);
    while let Some(e) = source {
        text += &format!(", {e}");
        source = e.source();
    }
    text
}

async fn get(path: &str) -> Result<Picture> {
    let encoded = format!("a={}", path.trim_start_matches('/').replace('+', "%2B"));
    let (_, address) = url::form_urlencoded::parse(encoded.as_bytes()).next().context("no address")?;
    let address = Url::parse(&address)?;
    if !["http", "https"].contains(&address.scheme()) {
        bail!("not a picture");
    }
    if let Some(picture) = lock(&KEPT).iter().find(|x| x.address == address.as_str()) {
        return Ok(picture.clone());
    }
    let deadline = Instant::now() + WAIT_FOR_VPN;
    let picture = loop {
        while !vpn::is_ready() && !vpn::is_information(address.as_str()) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let changes = *vpn::watch_changes().borrow();
        let result = download(&address).await;
        // The page never asks again, so not because of a switch or a dropout halfway.
        let interrupted = *vpn::watch_changes().borrow() != changes || !vpn::is_ready();
        if result.is_ok() || !interrupted || Instant::now() >= deadline {
            break result?;
        }
    };
    keep(picture.clone());
    Ok(picture)
}

async fn download(address: &Url) -> Result<Picture> {
    let mut response = get_client(address.as_str())?.get(address.clone()).send().await?.error_for_status()?;
    let kind = response.headers().get(header::CONTENT_TYPE).and_then(|x| x.to_str().ok());
    let kind = kind.filter(|x| x.starts_with("image/")).unwrap_or("application/octet-stream").to_string();
    let mut data = Vec::new();
    while let Some(part) = response.chunk().await? {
        data.extend_from_slice(&part);
        if data.len() > MAX_SIZE {
            bail!("too large");
        }
    }
    Ok(Picture { address: address.to_string(), kind, data })
}

fn keep(picture: Picture) {
    let mut kept = lock(&KEPT);
    kept.push_back(picture);
    let mut size: usize = kept.iter().map(|x| x.data.len()).sum();
    let most = (get_memory() / KEPT_SHARE).min(MAX_KEPT) as usize;
    while size > most {
        size -= kept.pop_front().map_or(size, |x| x.data.len());
    }
}

/// The same one for all of them, until the VPN changes.
/// Kept, so pictures from the same place share a connection.
fn get_client(address: &str) -> Result<Client> {
    static CLIENTS: [Mutex<Option<(u64, Client)>>; 2] = [const { Mutex::new(None) }; 2];
    let mut known = lock(&CLIENTS[usize::from(vpn::is_information(address))]);
    let now = *vpn::watch_changes().borrow();
    if let Some((_, client)) = known.as_ref().filter(|x| x.0 == now) {
        return Ok(client.clone());
    }
    let client = vpn::client_for(address)?.danger_accept_invalid_certs(true).timeout(TIMEOUT).build()?;
    *known = Some((now, client.clone()));
    Ok(client)
}
