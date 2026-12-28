//! The TV guide: what is on now and what comes next. Downloaded twice a day from the provider.

use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDateTime, Utc};
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;

use crate::titles::{get_country, simplify_channel};
use crate::{app_dirs, cache, log, sql, types::Channel, xtream};

/// Sent to the page when there is something new to show.
const UPDATED_EVENT: &str = "guide-updated";
const REFRESH_AFTER: i64 = 12 * 60 * 60;
/// How much of the guide is kept: a bit of the past, for what is on now, and the coming days.
const KEEP_BEFORE: i64 = 6 * 60 * 60;
const KEEP_AFTER: i64 = 4 * 24 * 60 * 60;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Of channels that don't say where they're from.
const HOME_COUNTRY: &str = "uk";

static REFRESHING: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Programme {
    title: String,
    description: String,
    start: i64,
    stop: i64,
}

#[derive(Debug, Serialize)]
pub struct NowPlaying {
    channel_id: i64,
    now: Option<Programme>,
    next: Option<Programme>,
}

#[derive(Debug, Serialize)]
pub struct Schedule {
    /// Whether the provider keeps what was on earlier.
    archive: bool,
    programmes: Vec<Programme>,
}

#[derive(Debug, Serialize)]
pub struct Row {
    channel_id: i64,
    programmes: Vec<Programme>,
}

/// A live channel, as the provider describes it.
#[derive(Debug, Deserialize)]
struct LiveStream {
    #[serde(default)]
    stream_id: serde_json::Value,
    name: Option<String>,
    epg_channel_id: Option<String>,
    #[serde(default)]
    tv_archive: serde_json::Value,
}

/// Downloads the guide of every playlist that has one, unless that was done recently.
pub async fn refresh(app: AppHandle, force: bool) -> Result<()> {
    let Ok(_refreshing) = REFRESHING.try_lock() else {
        return Ok(());
    };
    for source in sql::get_sources()?.into_iter().filter(|s| s.enabled) {
        let source_id = source.id.context("no source id")?;
        if xtream::with_login(source.clone()).is_none() || (!force && is_recent(source_id)?) {
            continue;
        }
        let xml = guide_path(source_id)?;
        let result = async {
            let streams: Vec<LiveStream> = xtream::get_live_streams(&source).await?;
            download(&source, &xml).await?;
            let path = xml.clone();
            tauri::async_runtime::spawn_blocking(move || save(source_id, streams, path)).await?
        }
        .await;
        _ = std::fs::remove_file(&xml);
        match result {
            Ok(count) => {
                log::log(format!("Saved {count} programmes to the TV guide"));
                app.emit(UPDATED_EVENT, ())?;
            }
            Err(e) => log::log(format!("Failed to refresh the TV guide: {e:#}")),
        }
    }
    Ok(())
}

fn is_recent(source_id: i64) -> Result<bool> {
    let conn = cache::get_guide()?;
    let mut query = conn.prepare("SELECT 1 FROM guide_updates WHERE source_id = ? AND updated > ?")?;
    Ok(query.exists(params![source_id, Utc::now().timestamp() - REFRESH_AFTER])?)
}

fn guide_path(source_id: i64) -> Result<PathBuf> {
    let folder = app_dirs::project_dirs()?.cache_dir().to_owned();
    std::fs::create_dir_all(&folder)?;
    Ok(folder.join(format!("guide-{source_id}.xml")))
}

/// Straight to a file, as a guide can be hundreds of megabytes.
async fn download(source: &crate::types::Source, path: &PathBuf) -> Result<()> {
    let (url, user_agent) = xtream::get_guide_url(source)?;
    let client = crate::vpn::client()?
        .user_agent(user_agent)
        .danger_accept_invalid_certs(true)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()?;
    let mut response = client.get(url).send().await.map_err(|e| e.without_url())?;
    if !response.status().is_success() {
        bail!("The provider answered with {}", response.status());
    }
    let mut file = std::io::BufWriter::new(File::create(path)?);
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
        file.write_all(&chunk)?;
    }
    file.flush()?;
    Ok(())
}

fn save(source_id: i64, streams: Vec<LiveStream>, path: PathBuf) -> Result<usize> {
    let mut conn = cache::get_guide()?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM programmes WHERE source_id = ?", [source_id])?;
    let guide = read_guide(BufReader::new(File::open(path)?), Utc::now().timestamp(), |id, p| {
        tx.prepare_cached("INSERT OR REPLACE INTO programmes VALUES (?, ?, ?, ?, ?, ?)")?
            .execute(params![source_id, id, p.start, p.stop, p.title, p.description])?;
        Ok(())
    })?;
    if guide.programmes == 0 {
        // Better to keep the old one.
        bail!("The guide is empty");
    }
    link_channels(&tx, source_id, &streams, &guide)?;
    tx.execute(
        "INSERT OR REPLACE INTO guide_updates VALUES (?, ?)",
        params![source_id, Utc::now().timestamp()],
    )?;
    tx.commit()?;
    Ok(guide.programmes)
}

/// Remembers which part of the guide belongs to which channel, by name: the numbers in a playlist
/// can be others than the provider's own. Providers often leave the guide out for some versions of
/// a channel, which then get it from one with nearly the same name.
fn link_channels(
    tx: &Transaction,
    source_id: i64,
    streams: &[LiveStream],
    guide: &Guide,
) -> Result<()> {
    tx.execute("DELETE FROM guide_channels WHERE source_id = ?", [source_id])?;
    let mut insert = tx.prepare("INSERT OR IGNORE INTO guide_channels VALUES (?, ?, ?, ?, ?)")?;
    for exact in [true, false] {
        for stream in streams {
            let (Some(name), Some(id)) = (&stream.name, &stream.epg_channel_id) else {
                continue;
            };
            let id = id.trim().to_lowercase();
            if !guide.ids.contains(&id) {
                continue;
            }
            let name = if exact { exact_name(name) } else { simplify_channel(name) };
            let stream_id = xtream::get_serde_json_u64(&stream.stream_id).map(|id| id as i64);
            let archive = xtream::get_serde_json_u64(&stream.tv_archive) == Some(1);
            insert.execute(params![source_id, name, stream_id, id, archive])?;
        }
    }
    for (name, id) in &guide.names {
        insert.execute(params![source_id, name, None::<i64>, id, false])?;
    }
    Ok(())
}

/// The sign keeps these apart from the simplified names, which have none.
fn exact_name(name: &str) -> String {
    format!("={}", name.trim())
}

#[derive(Debug, Default)]
struct Guide {
    programmes: usize,
    /// Channels that have programmes.
    ids: HashSet<String>,
    /// Simplified names of those, which several countries can share.
    names: Vec<(String, String)>,
}

/// Reads the XMLTV format bit by bit. `on_programme` gets everything around `now`.
fn read_guide(
    source: impl BufRead,
    now: i64,
    mut on_programme: impl FnMut(&str, &Programme) -> Result<()>,
) -> Result<Guide> {
    let mut reader = Reader::from_reader(source);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.allow_dangling_amp = true;
    let mut guide = Guide::default();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut buffer = Vec::new();
    let mut text = String::new();
    let mut channel = String::new();
    let mut current: Option<Programme> = None;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) => {
                text.clear();
                match tag.name().0 {
                    "channel" => channel = get_attribute(&tag, "id").unwrap_or_default().to_lowercase(),
                    "programme" => {
                        channel = get_attribute(&tag, "channel").unwrap_or_default().to_lowercase();
                        current = start_programme(&tag);
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(part)) => text.push_str(&part.into_inner()),
            Ok(Event::CData(part)) => text.push_str(&part.into_inner()),
            Ok(Event::GeneralRef(part)) => {
                if let Ok(Some(c)) = part.resolve_char_ref() {
                    text.push(c);
                } else if let Some(found) =
                    quick_xml::escape::resolve_predefined_entity(&part.into_inner())
                {
                    text.push_str(found);
                }
            }
            Ok(Event::End(tag)) => match tag.name().0 {
                "display-name" => names.push((simplify_channel(&text), channel.clone())),
                // Only the first of each, as some come in several languages.
                "title" => set_if_empty(current.as_mut().map(|p| &mut p.title), &text),
                "desc" => set_if_empty(current.as_mut().map(|p| &mut p.description), &text),
                "programme" => {
                    if let Some(programme) = current.take()
                        && programme.stop > now - KEEP_BEFORE
                        && programme.start < now + KEEP_AFTER
                        && !programme.title.is_empty()
                    {
                        on_programme(&channel, &programme)?;
                        guide.programmes += 1;
                        if !guide.ids.contains(&channel) {
                            guide.ids.insert(channel.clone());
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            // Half a guide is better than none.
            Err(e) => {
                log::log(format!("The TV guide has a mistake in it: {e}"));
                break;
            }
        }
        buffer.clear();
    }
    names.retain(|(_, id)| guide.ids.contains(id));
    guide.names = names;
    Ok(guide)
}

fn set_if_empty(field: Option<&mut String>, text: &str) {
    if let Some(field) = field.filter(|field| field.is_empty()) {
        *field = text.trim().to_string();
    }
}

fn get_attribute(tag: &BytesStart, name: &str) -> Option<String> {
    let attribute = tag.attributes().flatten().find(|a| a.key.0 == name)?;
    Some(attribute.normalized_value(XmlVersion::Implicit1_0).ok()?.trim().to_string())
}

fn start_programme(tag: &BytesStart) -> Option<Programme> {
    Some(Programme {
        title: String::new(),
        description: String::new(),
        start: parse_time(&get_attribute(tag, "start")?)?,
        stop: parse_time(&get_attribute(tag, "stop")?)?,
    })
}

/// Like "20261227213000 +0000".
fn parse_time(time: &str) -> Option<i64> {
    if let Ok(time) = DateTime::parse_from_str(time, "%Y%m%d%H%M%S %z") {
        return Some(time.timestamp());
    }
    let time = NaiveDateTime::parse_from_str(time.get(..14)?, "%Y%m%d%H%M%S").ok()?;
    Some(time.and_utc().timestamp())
}

struct Link {
    guide_id: String,
    source_id: i64,
    archive: bool,
}

fn find_link(channel: &Channel) -> Result<Option<Link>> {
    let Some(source_id) = channel.source_id else {
        return Ok(None);
    };
    let conn = cache::get_guide()?;
    let mut query = conn.prepare_cached(
        "SELECT guide_id, archive, stream_id FROM guide_channels
         WHERE source_id = ? AND name = ? ORDER BY rowid",
    )?;
    let own_id = xtream::get_stream_id(channel).map(|id| id as i64);
    let mut find = |name: String| {
        query
            .query_map(params![source_id, name], |row| {
                Ok(Link {
                    guide_id: row.get(0)?,
                    source_id,
                    // Earlier programmes are asked for by number.
                    archive: row.get(1)? && row.get::<_, Option<i64>>(2)? == own_id,
                })
            })?
            .collect::<rusqlite::Result<Vec<Link>>>()
    };
    let mut exact = find(exact_name(&channel.name))?;
    let mut similar = Vec::new();
    if exact.is_empty() {
        similar = find(simplify_channel(&channel.name))?;
    } else if exact.len() == 1 {
        return Ok(exact.pop());
    }
    if exact.is_empty() && similar.is_empty() {
        return Ok(None);
    }
    let group = channel.group_id.map(sql::get_group_name).transpose()?.flatten();
    let country = get_country(&channel.name).or_else(|| get_country(group.as_deref()?));
    let country = country.as_deref().unwrap_or(HOME_COUNTRY);
    // The provider chose these for this very name, so one of them is right.
    let place = exact.iter().position(|x| is_from(&x.guide_id, country));
    if !exact.is_empty() {
        return Ok(Some(exact.swap_remove(place.unwrap_or(0))));
    }
    // Channels like Boomerang exist in many countries, each with its own programmes.
    Ok(similar.into_iter().find(|x| is_from(&x.guide_id, country)))
}

/// Whether part of a guide, like "bbcone.uk", is for a country. Some are for no country.
fn is_from(guide_id: &str, country: &str) -> bool {
    match guide_id.rsplit_once('.') {
        Some((_, end)) if end.len() == 2 => end == country,
        _ => true,
    }
}

/// What starts after, or is still on at, a moment.
fn get_programmes(link: &Link, from: i64, limit: u32) -> Result<Vec<Programme>> {
    let conn = cache::get_guide()?;
    let programmes = conn
        .prepare_cached(
            "SELECT title, description, start, stop FROM programmes
             WHERE source_id = ? AND guide_id = ? AND stop > ? ORDER BY start LIMIT ?",
        )?
        .query_map(params![link.source_id, link.guide_id, from, limit], |row| {
            Ok(Programme {
                title: row.get(0)?,
                description: row.get(1)?,
                start: row.get(2)?,
                stop: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(programmes)
}

/// Channels without a guide are left out.
pub fn get_now_playing(channel_ids: Vec<i64>) -> Result<Vec<NowPlaying>> {
    let time = Utc::now().timestamp();
    let mut playing = Vec::new();
    for channel in sql::get_channels_by_ids(&channel_ids)? {
        let Some(link) = find_link(&channel)? else {
            continue;
        };
        let mut programmes = get_programmes(&link, time, 2)?.into_iter().peekable();
        let now = programmes.next_if(|p| p.start <= time);
        let next = programmes.next();
        if now.is_some() || next.is_some() {
            playing.push(NowPlaying {
                channel_id: channel.id.context("no channel id")?,
                now,
                next,
            });
        }
    }
    Ok(playing)
}

/// What several channels show during a part of the day.
pub fn get_timeline(channel_ids: Vec<i64>, from: i64, to: i64) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    for channel in sql::get_channels_by_ids(&channel_ids)? {
        let Some(link) = find_link(&channel)? else {
            continue;
        };
        let mut programmes = get_programmes(&link, from, 200)?;
        programmes.retain(|p| p.start < to);
        if !programmes.is_empty() {
            rows.push(Row {
                channel_id: channel.id.context("no channel id")?,
                programmes,
            });
        }
    }
    Ok(rows)
}

pub fn get_schedule(channel: Channel) -> Result<Schedule> {
    let Some(link) = find_link(&channel)? else {
        return Ok(Schedule {
            archive: false,
            programmes: Vec::new(),
        });
    };
    Ok(Schedule {
        archive: link.archive,
        programmes: get_programmes(&link, Utc::now().timestamp(), 400)?,
    })
}

#[cfg(test)]
mod test_guide {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><tv>
<channel id="BBC1.uk"><display-name>UK: BBC One HD</display-name><icon src="x"/></channel>
<channel id="empty.uk"><display-name>Empty</display-name></channel>
<programme start="20261227210000 +0000" stop="20261227220000 +0000" channel="bbc1.UK">
<title lang="en">Tom &amp; Jerry&#39;s <![CDATA[<Show>]]></title><title lang="cy">Arall</title><desc>A cat.</desc></programme>
<programme start="20261227230000 +0100" stop="20261227233000 +0100" channel="bbc1.uk"><title>News</title></programme>
<programme start="20251227210000 +0000" stop="20251227220000 +0000" channel="bbc1.uk"><title>Old</title></programme>
</tv>"#;

    #[test]
    fn reads_a_guide() {
        let now = parse_time("20261227213000 +0000").unwrap();
        let mut found = Vec::new();
        let guide = read_guide(XML.as_bytes(), now, |id, programme| {
            found.push((id.to_string(), programme.clone()));
            Ok(())
        })
        .unwrap();
        assert_eq!(guide.programmes, 2);
        assert_eq!(found[0].0, "bbc1.uk");
        assert_eq!(found[0].1.title, "Tom & Jerry's <Show>");
        assert_eq!(found[0].1.description, "A cat.");
        assert_eq!(found[1].1.title, "News");
        assert_eq!(found[1].1.start, found[0].1.stop);
        assert_eq!(guide.names, [("bbc one".to_string(), "bbc1.uk".to_string())]);
    }

    #[test]
    fn knows_where_a_guide_is_from() {
        assert!(is_from("skykids.uk", "uk"));
        assert!(!is_from("skykids.uk", "nz"));
        assert!(is_from("astonvilla.epl", "nz"));
    }
}
