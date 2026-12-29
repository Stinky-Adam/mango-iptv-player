//! A TV guide that someone adds to a playlist, by link or file. It fills in the channels that the provider has nothing for. In
//! the cache it has the number of its playlist with a minus, next to the provider's own.

use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use chrono::Utc;
use flate2::bufread::MultiGzDecoder;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{
    cache,
    guide::{self, LiveStream},
    media_type, sql,
    titles::{loosen_channel, simplify_channel},
    types::Source,
    utils, xtream,
};

/// How a guide that is packed with gzip starts.
const PACKED: [u8; 2] = [0x1f, 0x8b];
/// How much is looked at to see what something is.
const HEAD: usize = 1000;
const NOT_A_GUIDE: &str = "That isn't a TV guide. Guides are usually called epg.xml, guide.xml or epg.xml.gz.";

/// What the settings show about the guide of a playlist.
#[derive(Debug, Serialize)]
pub struct Info {
    /// Live channels with a guide from the provider, and from the added one.
    own: usize,
    added: usize,
    total: usize,
    address: Option<String>,
    updated: Option<i64>,
}

pub fn get_key(source_id: i64) -> i64 {
    -source_id
}

pub fn get_address(source_id: i64) -> Result<Option<String>> {
    let address = sql::get_conn()?
        .query_row("SELECT address FROM extra_guides WHERE source_id = ?", [source_id], |row| row.get(0))
        .optional()?;
    Ok(address)
}

pub fn get_info(source_id: i64) -> Result<Info> {
    let channels = get_channel_ids(source_id)?;
    let (own, added) = guide::count_links(&channels)?;
    let updated = cache::get_guide()?
        .query_row("SELECT updated FROM guide_updates WHERE source_id = ?", [get_key(source_id)], |row| row.get(0))
        .optional()?;
    Ok(Info { own, added, total: channels.len(), address: get_address(source_id)?, updated })
}

/// Only kept when it works. The errors are for the one who adds it.
pub async fn add(source: &Source, address: &str) -> Result<()> {
    let source_id = source.id.context("no source id")?;
    let address = tidy_address(address)?;
    load(source, &address).await?;
    sql::get_conn()?.execute("INSERT OR REPLACE INTO extra_guides VALUES (?, ?)", params![source_id, address])?;
    Ok(())
}

pub fn remove(source_id: i64) -> Result<()> {
    sql::get_conn()?.execute("DELETE FROM extra_guides WHERE source_id = ?", [source_id])?;
    guide::forget(get_key(source_id))
}

/// Gets the guide again, and keeps the parts that belong to a channel of the playlist.
pub async fn load(source: &Source, address: &str) -> Result<()> {
    let source_id = source.id.context("no source id")?;
    // Its guide codes, which match better than names. Without them it works too.
    let mut streams = guide::get_codes(source_id)?;
    if xtream::with_login(source.clone()).is_some() {
        streams.extend(xtream::get_live_streams::<Vec<LiveStream>>(source).await.unwrap_or_default());
    }
    if !is_link(address) {
        let path = PathBuf::from(address);
        return tauri::async_runtime::spawn_blocking(move || save(source_id, streams, &path)).await?;
    }
    let path = guide::guide_path(get_key(source_id))?;
    let result = async {
        download(source, address, &path).await?;
        let path = path.clone();
        tauri::async_runtime::spawn_blocking(move || save(source_id, streams, &path)).await?
    }
    .await;
    _ = std::fs::remove_file(&path);
    result
}

fn is_link(address: &str) -> bool {
    address.contains("://")
}

/// Whether a link goes to this computer, or another one on the same network.
fn is_at_home(link: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(link) else { return false };
    match url.host_str().unwrap_or_default().parse::<Ipv4Addr>() {
        Ok(ip) => ip.is_private() || ip.is_loopback(),
        Err(_) => url.host_str() == Some("localhost"),
    }
}

/// Also "copy as path" from the computer, which has quotes, and links without the first part.
fn tidy_address(address: &str) -> Result<String> {
    let address = address.trim().trim_matches('"').trim();
    if address.is_empty() {
        bail!("Paste a link or choose a file first.");
    }
    if Path::new(address).is_absolute() {
        return Ok(address.to_string());
    }
    let link = if is_link(address) { address.to_string() } else { format!("http://{address}") };
    match reqwest::Url::parse(&link) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host().is_some() && !link.contains(' ') => Ok(link),
        _ => bail!("That isn't a link. It has to start with http:// or https://."),
    }
}

async fn download(source: &Source, address: &str, path: &Path) -> Result<()> {
    let user_agent = utils::get_user_agent_from_source(source)?;
    let client = if is_at_home(address) {
        // The VPN can't reach those, and they don't use the internet. Without following it to somewhere that does.
        reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).user_agent(user_agent).build()?
    } else {
        guide::get_client(&user_agent)?
    };
    let response = client.get(address).send().await.map_err(|e| e.without_url());
    let mut response = response.context("That link can't be reached. Check it for mistakes, and try again.")?;
    match response.status().as_u16() {
        200..300 => {}
        404 | 410 => bail!("There is nothing at that link. Check it for mistakes."),
        401 | 403 => bail!("That website refuses to give the guide."),
        other => bail!("That website doesn't give the guide right now (error {other}). Try again later."),
    }
    const STOPPED: &str = "The download of the guide stopped halfway. Try again.";
    let mut file = std::io::BufWriter::new(File::create(path)?);
    let mut head = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url()).context(STOPPED)? {
        // Someone may paste the link of a channel, which never ends.
        if head.len() < HEAD {
            head.extend_from_slice(&chunk);
            if head.len() >= HEAD {
                check(&head)?;
            }
        }
        file.write_all(&chunk).context("The guide couldn't be saved. Is the disk full?")?;
    }
    file.flush().context("The guide couldn't be saved. Is the disk full?")?;
    Ok(())
}

/// Whether something can be a guide, by how it starts.
fn check(head: &[u8]) -> Result<()> {
    if head.starts_with(&PACKED) {
        return Ok(());
    }
    if head.starts_with(b"PK") || head.starts_with(b"\xfd7zXZ") || head.starts_with(b"7z") {
        bail!("That guide is packed in a way the app can't open. Look for one that ends in .xml or .xml.gz.");
    }
    let text = String::from_utf8_lossy(&head[..head.len().min(HEAD)]).to_lowercase();
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("#extm3u") {
        bail!("That's a playlist, not a TV guide.");
    }
    if text.starts_with("<!doctype html") || text.starts_with("<html") {
        bail!("That link opens a website, not the guide itself. Look on it for a link that ends in .xml or .xml.gz.");
    }
    if !text.starts_with('<') {
        bail!(NOT_A_GUIDE);
    }
    Ok(())
}

fn open(path: &Path) -> Result<Box<dyn BufRead>> {
    let file = File::open(path).context("That file can't be opened. Is it still there?")?;
    let mut file = BufReader::new(file);
    let mut unpacked: Box<dyn BufRead> = if file.fill_buf()?.starts_with(&PACKED) {
        Box::new(BufReader::new(MultiGzDecoder::new(file)))
    } else {
        Box::new(file)
    };
    check(unpacked.fill_buf().context(NOT_A_GUIDE)?)?;
    Ok(unpacked)
}

fn save(source_id: i64, streams: Vec<LiveStream>, path: &Path) -> Result<()> {
    let now = Utc::now().timestamp();
    // First only what is in it: guides can have thousands of channels that aren't in the playlist.
    let mut guide = guide::read_guide(open(path)?, now, |_, p| Ok(p.stop > now))?;
    if guide.programmes == 0 {
        bail!("There is nothing in that guide for today or later.");
    }
    let channels = get_channel_names(source_id)?;
    let names: HashSet<String> = channels.iter().map(|x| loosen_channel(&simplify_channel(x))).collect();
    guide.names.iter_mut().for_each(|(name, _)| *name = loosen_channel(name));
    guide.names.retain(|(name, _)| !name.is_empty() && names.contains(name));
    let mut wanted: HashSet<String> = guide.names.iter().map(|(_, id)| id.clone()).collect();
    wanted.extend(streams.iter().filter_map(LiveStream::get_guide_id).filter(|id| guide.ids.contains(id)));
    if wanted.is_empty() {
        bail!("That guide works, but none of its channels are in this playlist.");
    }
    guide.ids = wanted;
    guide::replace(get_key(source_id), &streams, &guide, now, open(path)?)
}

fn get_channel_names(source_id: i64) -> Result<Vec<String>> {
    let names = sql::get_conn()?
        .prepare("SELECT DISTINCT name FROM channels WHERE source_id = ? AND media_type = ?")?
        .query_map(params![source_id, media_type::LIVESTREAM], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

fn get_channel_ids(source_id: i64) -> Result<Vec<i64>> {
    let ids = sql::get_conn()?
        .prepare("SELECT id FROM channels WHERE source_id = ? AND media_type = ? AND hidden = 0")?
        .query_map(params![source_id, media_type::LIVESTREAM], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

#[cfg(test)]
mod test_extra_guide {
    use super::*;

    #[test]
    fn tidies_what_is_pasted() {
        assert_eq!(tidy_address(" https://a.test/epg.xml.gz ").unwrap(), "https://a.test/epg.xml.gz");
        assert_eq!(tidy_address("a.test/epg.xml").unwrap(), "http://a.test/epg.xml");
        for wrong in ["", "\"\"", "my guide", "ftp://a.test/epg.xml", "http://"] {
            assert!(tidy_address(wrong).is_err(), "{wrong}");
        }
        #[cfg(windows)]
        assert_eq!(tidy_address("\"C:\\My files\\epg.xml\"").unwrap(), "C:\\My files\\epg.xml");
    }

    #[test]
    fn only_goes_around_the_vpn_at_home() {
        assert!(is_at_home("http://192.168.1.20:8080/epg.xml") && is_at_home("http://localhost/epg.xml"));
        assert!(!is_at_home("http://192.168.1.20.a.test/epg.xml") && !is_at_home("https://8.8.8.8/epg.xml"));
    }

    #[test]
    fn knows_what_is_no_guide() {
        for right in ["<?xml version=\"1.0\"?><tv>", "\u{feff}\n<tv>", "<!DOCTYPE tv SYSTEM \"xmltv.dtd\"><tv>"] {
            assert!(check(right.as_bytes()).is_ok(), "{right}");
        }
        for wrong in ["#EXTM3U\n", "<!DOCTYPE html><html>", "PK\u{3}\u{4}", "Not found", "", "G@\u{0}video"] {
            assert!(check(wrong.as_bytes()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn opens_packed_guides() {
        let path = std::env::temp_dir().join(format!("mango-guide-{}.gz", std::process::id()));
        let mut packed = flate2::write::GzEncoder::new(File::create(&path).unwrap(), Default::default());
        packed.write_all(b"<tv></tv>").unwrap();
        packed.finish().unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut open(&path).unwrap(), &mut text).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(text, "<tv></tv>");
    }
}
