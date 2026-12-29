//! The TV guide: what is on now and what comes next. Downloaded twice a day from the provider, and from links that someone added
//! (extra_guide.rs).

use std::{
    collections::{HashMap, HashSet},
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
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;

use crate::titles::{get_country, loosen_channel, simplify_channel};
use crate::{app_dirs, cache, edits, extra_guide, log, logos, scheduled, sql, types::Channel, xtream};

/// Sent to the page when there is something new to show.
const UPDATED_EVENT: &str = "guide-updated";
const REFRESH_AFTER: i64 = 12 * 60 * 60;
/// How many programmes a search looks at, and how many it gives.
const MAX_MATCHES: u32 = 1000;
const MAX_SHOWINGS: usize = 40;
const MAX_LISTED: usize = 60;
/// How much of the guide is kept: a bit of the past, for what is on now, and the coming days.
const KEEP_BEFORE: i64 = 6 * 60 * 60;
/// Of channels with catch-up, on which that can still be watched.
const KEEP_PAST: i64 = 7 * 24 * 60 * 60;
const KEEP_AFTER: i64 = 4 * 24 * 60 * 60;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Of channels that don't say where they're from.
pub const HOME_COUNTRY: &str = "uk";

static REFRESHING: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Programme {
    pub title: String,
    pub description: String,
    pub start: i64,
    pub stop: i64,
}

#[derive(Debug, Serialize)]
pub struct NowPlaying {
    channel_id: i64,
    now: Option<Programme>,
    next: Option<Programme>,
}

#[derive(Debug, Serialize)]
pub struct Schedule {
    programmes: Vec<Programme>,
}

#[derive(Debug, Serialize)]
pub struct Row {
    channel_id: i64,
    programmes: Vec<Programme>,
}

/// A programme that was searched for, and where it's on.
#[derive(Debug, Serialize)]
pub struct Showing {
    programme: Programme,
    channel: Channel,
}

/// A live channel, as the provider describes it.
#[derive(Debug, Default, Deserialize)]
pub struct LiveStream {
    #[serde(default)]
    stream_id: serde_json::Value,
    name: Option<String>,
    epg_channel_id: Option<String>,
    #[serde(default)]
    tv_archive: serde_json::Value,
    #[serde(default)]
    tv_archive_duration: serde_json::Value,
}

impl LiveStream {
    /// Whether the provider keeps what was on earlier.
    fn has_catch_up(&self) -> bool {
        xtream::get_serde_json_u64(&self.tv_archive) == Some(1)
    }

    pub fn get_guide_id(&self) -> Option<String> {
        Some(self.epg_channel_id.as_ref()?.trim().to_lowercase()).filter(|x| !x.is_empty())
    }
}

/// Downloads the guide of every playlist that has one, unless that was done recently.
pub async fn refresh(app: AppHandle, force: bool) -> Result<()> {
    let Ok(_refreshing) = REFRESHING.try_lock() else {
        return Ok(());
    };
    refresh_own(&app, force).await?;
    for source in sql::get_sources()?.into_iter().filter(|s| s.enabled) {
        let source_id = source.id.context("no source id")?;
        for added in extra_guide::get_added(source_id)? {
            if !force && is_recent(added.key)? {
                continue;
            }
            match extra_guide::load(&source, &added).await {
                Ok(()) => tell(&app)?,
                Err(e) => log::log(format!("Failed to refresh an added TV guide: {e:#}")),
            }
        }
    }
    Ok(())
}

/// Adds a guide to a playlist, once a refresh that is busy is done.
pub async fn add_extra(app: AppHandle, source_id: i64, address: &str) -> Result<()> {
    let _refreshing = REFRESHING.lock().await;
    extra_guide::add(&sql::get_source_from_id(source_id)?, address).await?;
    tell(&app)
}

pub async fn remove_extra(app: AppHandle, key: i64) -> Result<()> {
    let _refreshing = REFRESHING.lock().await;
    extra_guide::remove(key)?;
    tell(&app)
}

/// After someone chose another guide for a channel. Of an added guide only what is used is kept, so it may have to be fetched again.
/// Says whether there is something on now or later.
pub async fn use_chosen(app: AppHandle, channel: &Channel) -> Result<bool> {
    let Some(choice) = edits::get_guide(channel) else {
        tell(&app)?;
        return Ok(true);
    };
    let link = Link { source_id: choice.key, guide_id: choice.id };
    if !has_programmes(&link)? && link.source_id < 0 {
        let _refreshing = REFRESHING.lock().await;
        let source_id = extra_guide::get_playlist(link.source_id);
        let added = extra_guide::get_added(source_id)?.into_iter().find(|x| x.key == link.source_id);
        extra_guide::load(&sql::get_source_from_id(source_id)?, &added.context("That guide isn't there any more")?).await?;
    }
    tell(&app)?;
    has_programmes(&link)
}

/// That there is a new guide.
fn tell(app: &AppHandle) -> Result<()> {
    app.emit(UPDATED_EVENT, ())?;
    if let Err(e) = scheduled::follow_guide(app) {
        log::log(format!("Failed to follow the TV guide: {e:?}"));
    }
    Ok(())
}

async fn refresh_own(app: &AppHandle, force: bool) -> Result<()> {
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
                tell(app)?;
            }
            Err(e) => log::log(format!("Failed to refresh the TV guide: {e:#}")),
        }
    }
    Ok(())
}

fn is_recent(source_id: i64) -> Result<bool> {
    let conn = cache::get_guide()?;
    // The list of its channels came later, so it can be missing.
    let mut query = conn.prepare(
        "SELECT 1 FROM guide_updates u WHERE source_id = ? AND updated > ?
         AND EXISTS (SELECT 1 FROM guide_lists l WHERE l.source_id = u.source_id)",
    )?;
    Ok(query.exists(params![source_id, Utc::now().timestamp() - REFRESH_AFTER])?)
}

/// Removes everything that is known of a playlist's guide.
pub fn forget(source_id: i64) -> Result<()> {
    let mut conn = cache::get_guide()?;
    let tx = conn.transaction()?;
    for table in ["programmes", "guide_channels", "guide_lists", "guide_updates", "guide_codes", "catch_up"] {
        tx.execute(&format!("DELETE FROM {table} WHERE source_id = ?"), [source_id])?;
    }
    tx.commit()?;
    Ok(())
}

pub fn guide_path(source_id: i64) -> Result<PathBuf> {
    let folder = app_dirs::project_dirs()?.cache_dir().to_owned();
    std::fs::create_dir_all(&folder)?;
    Ok(folder.join(format!("guide-{source_id}.xml")))
}

pub fn get_client(user_agent: &str) -> Result<reqwest::Client> {
    let client = crate::vpn::client()?
        .user_agent(user_agent)
        .danger_accept_invalid_certs(true)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()?;
    Ok(client)
}

/// Straight to a file, as a guide can be hundreds of megabytes.
async fn download(source: &crate::types::Source, path: &PathBuf) -> Result<()> {
    let (url, user_agent) = xtream::get_guide_url(source)?;
    let client = get_client(&user_agent)?;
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
    let now = Utc::now().timestamp();
    let with_past: HashSet<String> =
        streams.iter().filter(|x| x.has_catch_up()).filter_map(LiveStream::get_guide_id).collect();
    // A new guide often has less of the past than there was.
    tx.execute(
        "DELETE FROM programmes WHERE source_id = ?
         AND (stop > ? OR stop <= ? OR guide_id NOT IN (SELECT value FROM json_each(?)))",
        params![source_id, now - KEEP_BEFORE, now - KEEP_PAST, serde_json::to_string(&with_past)?],
    )?;
    let guide = read_guide(BufReader::new(File::open(path)?), now, |id, p| {
        if p.stop <= now - KEEP_BEFORE && !with_past.contains(id) {
            return Ok(false);
        }
        tx.prepare_cached("INSERT OR REPLACE INTO programmes VALUES (?, ?, ?, ?, ?, ?)")?
            .execute(params![source_id, id, p.start, p.stop, p.title, p.description])?;
        Ok(true)
    })?;
    if guide.programmes == 0 {
        // Better to keep the old one.
        bail!("The guide is empty");
    }
    link_channels(&tx, source_id, &streams, &guide)?;
    save_list(&tx, source_id, &guide)?;
    save_catch_up(&tx, source_id, &streams)?;
    tx.execute(
        "INSERT OR REPLACE INTO guide_updates VALUES (?, ?)",
        params![source_id, Utc::now().timestamp()],
    )?;
    tx.commit()?;
    Ok(guide.programmes)
}

/// Saves the channels of an added guide that `guide` says, instead of what there was.
pub fn replace(key: i64, streams: &[LiveStream], guide: &Guide, now: i64, source: impl BufRead) -> Result<()> {
    let mut conn = cache::get_guide()?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM programmes WHERE source_id = ?", [key])?;
    read_guide(source, now, |id, p| {
        if p.stop <= now - KEEP_BEFORE || !guide.ids.contains(id) {
            return Ok(false);
        }
        tx.prepare_cached("INSERT OR REPLACE INTO programmes VALUES (?, ?, ?, ?, ?, ?)")?
            .execute(params![key, id, p.start, p.stop, p.title, p.description])?;
        Ok(true)
    })?;
    link_channels(&tx, key, streams, guide)?;
    save_list(&tx, key, guide)?;
    tx.execute("INSERT OR REPLACE INTO guide_updates VALUES (?, ?)", params![key, now])?;
    tx.commit()?;
    Ok(())
}

/// Every channel in a guide, so someone can search them.
fn save_list(tx: &Transaction, key: i64, guide: &Guide) -> Result<()> {
    tx.execute("DELETE FROM guide_lists WHERE source_id = ?", [key])?;
    let mut insert = tx.prepare("INSERT OR IGNORE INTO guide_lists VALUES (?, ?, ?)")?;
    for (id, name) in &guide.channels {
        insert.execute(params![key, id, name])?;
    }
    Ok(())
}

/// The guide codes in a playlist, with the names of their channels: `tvg-id` in an M3U.
pub fn save_codes(source_id: i64, codes: &[(String, String)]) -> Result<()> {
    let mut conn = cache::get_guide()?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM guide_codes WHERE source_id = ?", [source_id])?;
    for (name, code) in codes {
        tx.prepare_cached("INSERT OR IGNORE INTO guide_codes VALUES (?, ?, ?)")?.execute(params![source_id, name, code])?;
    }
    tx.commit()?;
    Ok(())
}

pub fn get_codes(source_id: i64) -> Result<Vec<LiveStream>> {
    let codes = cache::get_guide()?
        .prepare("SELECT name, guide_id FROM guide_codes WHERE source_id = ?")?
        .query_map([source_id], |row| {
            Ok(LiveStream { name: row.get(0)?, epg_channel_id: row.get(1)?, ..Default::default() })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(codes)
}

/// Remembers how many days the provider keeps of each channel.
fn save_catch_up(tx: &Transaction, source_id: i64, streams: &[LiveStream]) -> Result<()> {
    tx.execute("DELETE FROM catch_up WHERE source_id = ?", [source_id])?;
    let mut insert = tx.prepare("INSERT OR REPLACE INTO catch_up VALUES (?, ?, ?)")?;
    for stream in streams.iter().filter(|x| x.has_catch_up()) {
        let stream_id = xtream::get_serde_json_u64(&stream.stream_id).map(|id| id as i64);
        let days = xtream::get_serde_json_u64(&stream.tv_archive_duration).map(|days| days as i64);
        insert.execute(params![source_id, stream_id, days])?;
    }
    Ok(())
}

/// Adds what was on earlier, from the provider's own list of a channel. The guide itself often has less of that.
pub fn add_past(channel: &Channel, programmes: &[Programme]) -> Result<()> {
    let Some(link) = find_link(channel)? else { return Ok(()) };
    let mut conn = cache::get_guide()?;
    let tx = conn.transaction()?;
    let known: HashSet<i64> = tx
        .prepare("SELECT start FROM programmes WHERE source_id = ? AND guide_id = ?")?
        .query_map(params![link.source_id, link.guide_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let first = known.iter().min().copied().unwrap_or(i64::MAX);
    // Only what is missing at the beginning, so nothing overlaps.
    for p in programmes.iter().filter(|x| x.stop <= first) {
        tx.prepare_cached("INSERT OR IGNORE INTO programmes VALUES (?, ?, ?, ?, ?, ?)")?
            .execute(params![link.source_id, link.guide_id, p.start, p.stop, p.title, p.description])?;
    }
    tx.commit()?;
    Ok(())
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
            let (Some(name), Some(id)) = (&stream.name, stream.get_guide_id()) else {
                continue;
            };
            if !guide.ids.contains(&id) {
                continue;
            }
            let name = if exact { exact_name(name) } else { get_simple_name(source_id, name) };
            let stream_id = xtream::get_serde_json_u64(&stream.stream_id).map(|id| id as i64);
            insert.execute(params![source_id, name, stream_id, id, stream.has_catch_up()])?;
        }
    }
    for (name, id) in &guide.names {
        insert.execute(params![source_id, name, None::<i64>, id, false])?;
    }
    Ok(())
}

/// The provider writes the names in its guide like those in its playlist. Other guides have their own ways.
fn get_simple_name(source_id: i64, name: &str) -> String {
    let name = simplify_channel(name);
    if source_id < 0 { loosen_channel(&name) } else { name }
}

/// The sign keeps these apart from the simplified names, which have none.
fn exact_name(name: &str) -> String {
    format!("={}", name.trim())
}

#[derive(Debug, Default)]
pub struct Guide {
    pub programmes: usize,
    /// Channels that have programmes.
    pub ids: HashSet<String>,
    /// Simplified names of those, which several countries can share.
    pub names: Vec<(String, String)>,
    /// All of them, with their code first, and what the guide calls them.
    pub channels: Vec<(String, String)>,
}

/// Reads the XMLTV format bit by bit. `on_programme` gets everything around `now`, and says whether it's worth keeping.
pub fn read_guide(
    source: impl BufRead,
    now: i64,
    mut on_programme: impl FnMut(&str, &Programme) -> Result<bool>,
) -> Result<Guide> {
    let mut reader = Reader::from_reader(source);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.allow_dangling_amp = true;
    let mut guide = Guide::default();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut channels: Vec<(String, String)> = Vec::new();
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
                "display-name" => {
                    names.push((simplify_channel(&text), channel.clone()));
                    // Some have more than one, right after each other.
                    if !text.trim().is_empty() && channels.last().is_none_or(|(id, _)| *id != channel) {
                        channels.push((channel.clone(), text.trim().to_string()));
                    }
                }
                // Only the first of each, as some come in several languages.
                "title" => set_if_empty(current.as_mut().map(|p| &mut p.title), &text),
                "desc" => set_if_empty(current.as_mut().map(|p| &mut p.description), &text),
                "programme" => {
                    if let Some(programme) = current.take()
                        && programme.stop > now - KEEP_PAST
                        && programme.start < now + KEEP_AFTER
                        && !programme.title.is_empty()
                        && on_programme(&channel, &programme)?
                    {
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
    channels.retain(|(id, _)| guide.ids.contains(id));
    // Those without a name.
    let named: HashSet<&String> = channels.iter().map(|(id, _)| id).collect();
    let nameless: Vec<_> = guide.ids.iter().filter(|id| !named.contains(id)).map(|id| (id.clone(), id.clone())).collect();
    channels.extend(nameless);
    guide.channels = channels;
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
}

/// What someone chose, or else the provider's guide, and the added ones when that has nothing for this channel.
fn find_link(channel: &Channel) -> Result<Option<Link>> {
    let Some(source_id) = channel.source_id else {
        return Ok(None);
    };
    if let Some(choice) = edits::get_guide(channel) {
        let link = Link { source_id: choice.key, guide_id: choice.id };
        if has_programmes(&link)? {
            return Ok(Some(link));
        }
    }
    let own = find_link_in(source_id, channel)?;
    if let Some(link) = &own
        && has_programmes(link)?
    {
        return Ok(own);
    }
    for added in extra_guide::get_added(source_id)? {
        if let Some(link) = find_link_in(added.key, channel)?
            && has_programmes(&link)?
        {
            return Ok(Some(link));
        }
    }
    Ok(own)
}

/// On now or later.
fn has_programmes(link: &Link) -> Result<bool> {
    let conn = cache::get_guide()?;
    let mut query = conn.prepare_cached("SELECT 1 FROM programmes WHERE source_id = ? AND guide_id = ? AND stop > ? LIMIT 1")?;
    Ok(query.exists(params![link.source_id, link.guide_id, Utc::now().timestamp()])?)
}

/// How many of these channels each guide is used for.
pub fn count_links(channel_ids: &[i64]) -> Result<HashMap<i64, usize>> {
    let mut used = HashMap::new();
    for ids in channel_ids.chunks(500) {
        for channel in sql::get_channels_by_ids(ids)? {
            if let Some(link) = find_link(&channel)?
                && has_programmes(&link)?
            {
                *used.entry(link.source_id).or_default() += 1;
            }
        }
    }
    Ok(used)
}

fn find_link_in(source_id: i64, channel: &Channel) -> Result<Option<Link>> {
    let conn = cache::get_guide()?;
    let mut query = conn.prepare_cached(
        "SELECT guide_id FROM guide_channels
         WHERE source_id = ? AND name = ? ORDER BY rowid",
    )?;
    let mut find = |name: String| {
        query
            .query_map(params![source_id, name], |row| {
                Ok(Link { guide_id: row.get(0)?, source_id })
            })?
            .collect::<rusqlite::Result<Vec<Link>>>()
    };
    let mut exact = find(exact_name(&channel.name))?;
    let mut similar = Vec::new();
    if exact.is_empty() {
        similar = find(get_simple_name(source_id, &channel.name))?;
    } else if exact.len() == 1 {
        return Ok(exact.pop());
    }
    if exact.is_empty() && similar.is_empty() {
        return Ok(None);
    }
    let group = channel.group_id.map(sql::get_group_name).transpose()?.flatten();
    let known = get_country(&channel.name).or_else(|| get_country(group.as_deref()?));
    let country = known.as_deref().unwrap_or(HOME_COUNTRY);
    // The provider chose these for this very name, so one of them is right.
    let place = exact.iter().position(|x| is_from(&x.guide_id, country));
    if !exact.is_empty() {
        return Ok(Some(exact.swap_remove(place.unwrap_or(0))));
    }
    // Channels like Boomerang exist in many countries, each with its own programmes.
    let place = similar.iter().position(|x| is_from(&x.guide_id, country));
    // A guide that was added for this playlist is probably from the right country, also when nothing says which that is.
    let place = place.or((source_id < 0 && known.is_none()).then_some(0));
    Ok(place.map(|x| similar.swap_remove(x)))
}

/// Whether part of a guide, like "bbcone.uk", is for a country. Some are for no country.
fn is_from(guide_id: &str, country: &str) -> bool {
    match guide_id.rsplit_once('.') {
        Some((_, end)) if end.len() == 2 => end == country || (end == "gb" && country == "uk"),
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
        return Ok(Schedule { programmes: Vec::new() });
    };
    Ok(Schedule {
        programmes: get_programmes(&link, Utc::now().timestamp(), 400)?,
    })
}

/// The same programme in a newer guide, when it's on up to `within` seconds earlier or later.
pub fn find_again(channel: &Channel, title: &str, start: i64, within: i64) -> Result<Option<Programme>> {
    let Some(link) = find_link(channel)? else {
        return Ok(None);
    };
    let programmes = get_programmes(&link, start - within, 400)?.into_iter();
    let distance = |x: &Programme| (x.start - start).abs();
    Ok(programmes.filter(|x| x.title == title && distance(x) <= within).min_by_key(distance))
}

/// What is on now or later with every word in its title. The ones with exactly that title come first, and then those that begin
/// with it.
pub fn search(query: &str, source_ids: &[i64]) -> Result<Vec<Showing>> {
    let found = find_programmes(query, source_ids)?;
    let guides: HashSet<(i64, &str)> = found.iter().map(|(source_id, id, _)| (*source_id, id.as_str())).collect();
    let channels = find_channels(&guides)?;
    let mut showings: Vec<Showing> = Vec::new();
    for (source_id, guide_id, programme) in found {
        let Some(channel) = channels.get(&(source_id, guide_id)) else {
            continue;
        };
        // Channels often have a version for every region.
        if let Some(same) = showings.iter_mut().find(|x| x.programme == programme) {
            if is_better(channel, &same.channel) {
                same.channel = channel.clone();
            }
        } else if showings.len() < MAX_SHOWINGS {
            showings.push(Showing { programme, channel: channel.clone() });
        }
    }
    Ok(showings)
}

fn find_programmes(query: &str, source_ids: &[i64]) -> Result<Vec<(i64, String, Programme)>> {
    let escape = |x: &str| x.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    let query = query.trim();
    let words: Vec<String> = query.split_whitespace().map(|x| format!("%{}%", escape(x))).collect();
    if words.is_empty() || source_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut keys: HashSet<i64> = source_ids.iter().copied().collect();
    for source_id in source_ids {
        keys.extend(extra_guide::get_added(*source_id)?.into_iter().map(|x| x.key));
    }
    keys.extend(edits::get_guides().into_iter().filter(|(source_id, ..)| source_ids.contains(source_id)).map(|(.., x)| x.key));
    let ids = keys.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ");
    let filter = vec!["title LIKE ? ESCAPE '\\'"; words.len()].join(" AND ");
    let sql = format!(
        "SELECT source_id, guide_id, title, description, start, stop FROM programmes
         WHERE source_id IN ({ids}) AND stop > {} AND {filter}
         ORDER BY title LIKE ? ESCAPE '\\' DESC, title LIKE ? ESCAPE '\\' DESC, start LIMIT {MAX_MATCHES}",
        Utc::now().timestamp()
    );
    let params = words.into_iter().chain([escape(query), format!("{}%", escape(query))]);
    let found = cache::get_guide()?
        .prepare(&sql)?
        .query_map(rusqlite::params_from_iter(params), |row| {
            let programme =
                Programme { title: row.get(2)?, description: row.get(3)?, start: row.get(4)?, stop: row.get(5)? };
            Ok((row.get(0)?, row.get(1)?, programme))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

/// A channel in one of the guides.
#[derive(Debug, Serialize)]
pub struct Listed {
    key: i64,
    id: String,
    name: String,
    /// Which guide it's in.
    guide: String,
    /// What is on, if that is known.
    now: Option<String>,
}

/// The channels in every guide of the playlists that are on, to choose one for a channel of `source_id`.
pub fn search_lists(query: &str, source_id: Option<i64>) -> Result<Vec<Listed>> {
    let Some(wanted) = logos::Wanted::new(query) else { return Ok(Vec::new()) };
    let sources: Vec<_> = sql::get_sources()?.into_iter().filter(|x| x.enabled).collect();
    let mut guides = Vec::new();
    for source in &sources {
        let id = source.id.context("no source id")?;
        let of = if sources.len() > 1 { format!(" ({})", source.name) } else { String::new() };
        let place = usize::from(Some(id) != source_id);
        guides.push((place, id, format!("Your provider{of}")));
        guides.extend(extra_guide::get_added(id)?.into_iter().map(|x| (place, x.key, extra_guide::get_name(&x.address))));
    }
    // The playlist's own ones first.
    guides.sort_by_key(|(place, ..)| *place);
    let conn = cache::get_guide()?;
    let mut list = conn.prepare("SELECT guide_id, name FROM guide_lists WHERE source_id = ?")?;
    let mut found = Vec::new();
    for (order, (_, key, guide)) in guides.iter().enumerate() {
        let mut rows = list.query([key])?;
        while let Some(row) = rows.next()? {
            let (id, name): (String, String) = (row.get(0)?, row.get(1)?);
            // Guides write "SkySp Cricket HD" too.
            let loose = loosen_channel(&simplify_channel(&name));
            let Some(score) = wanted.score(&name).into_iter().chain(wanted.score(&loose)).min() else { continue };
            found.push(((score.0, score.1, !is_from(&id, HOME_COUNTRY), score.2, order, score.3), *key, id, name, guide));
        }
    }
    let least = found.iter().map(|(score, ..)| score.0).min().unwrap_or_default();
    found.retain(|(score, ..)| score.0 == least);
    found.sort_by(|a, b| (a.0, &a.3).cmp(&(b.0, &b.3)));
    let time = Utc::now().timestamp();
    let mut on_now = conn
        .prepare("SELECT title FROM programmes WHERE source_id = ? AND guide_id = ? AND start <= ? AND stop > ? ORDER BY start DESC LIMIT 1")?;
    found
        .into_iter()
        .take(MAX_LISTED)
        .map(|(_, key, id, name, guide)| {
            let now = on_now.query_row(params![key, id, time, time], |row| row.get(0)).optional()?;
            Ok(Listed { key, id, name, guide: guide.clone(), now })
        })
        .collect()
}

/// Every programme that is on now or later, once.
pub fn get_titles() -> Result<Vec<String>> {
    let titles = cache::get_guide()?
        .prepare("SELECT DISTINCT title FROM programmes WHERE stop > ?")?
        .query_map([Utc::now().timestamp()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(titles)
}

/// Everything that starts between these moments, on every channel.
pub fn read_programmes(from: i64, to: i64, mut on_programme: impl FnMut(i64, String, Programme)) -> Result<()> {
    let conn = cache::get_guide()?;
    let mut query = conn.prepare_cached(
        "SELECT source_id, guide_id, title, description, start, stop FROM programmes WHERE start BETWEEN ? AND ?",
    )?;
    let mut rows = query.query([from, to])?;
    while let Some(row) = rows.next()? {
        let programme =
            Programme { title: row.get(2)?, description: row.get(3)?, start: row.get(4)?, stop: row.get(5)? };
        on_programme(row.get(0)?, row.get(1)?, programme);
    }
    Ok(())
}

/// Whether any channel has something on now or later.
pub fn is_there() -> Result<bool> {
    let now = Utc::now().timestamp();
    Ok(cache::get_guide()?.query_row("SELECT EXISTS (SELECT 1 FROM programmes WHERE stop > ?)", [now], |row| row.get(0))?)
}

/// Until when most channels have programmes. Those from abroad often have less, so they only count when there are no others.
pub fn get_end() -> Result<Option<i64>> {
    let all: Vec<(String, i64)> = cache::get_guide()?
        .prepare("SELECT guide_id, max(stop) FROM programmes GROUP BY source_id, guide_id HAVING max(stop) > ?")?
        .query_map([Utc::now().timestamp()], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let home = format!(".{HOME_COUNTRY}");
    let mut ends: Vec<i64> = all.iter().filter(|(id, _)| id.ends_with(&home)).map(|(_, end)| *end).collect();
    if ends.is_empty() {
        ends = all.into_iter().map(|(_, end)| end).collect();
    }
    ends.sort_unstable();
    Ok(ends.get(ends.len() / 2).copied())
}

/// The best channel for each of these parts of the guide. The other way round from `find_link`.
pub fn find_channels(guides: &HashSet<(i64, &str)>) -> Result<HashMap<(i64, String), Channel>> {
    let names: HashSet<(i64, String)> = cache::get_guide()?
        .prepare("SELECT source_id, guide_id, name FROM guide_channels")?
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?)))?
        .filter_map(Result::ok)
        .filter(|(source_id, guide_id, _)| guides.contains(&(*source_id, guide_id.as_str())))
        .map(|(source_id, _, name)| (extra_guide::get_playlist(source_id), name))
        .collect();
    let chosen: HashSet<(i64, String)> = edits::get_guides()
        .into_iter()
        .filter(|(.., x)| guides.contains(&(x.key, x.id.as_str())))
        .map(|(source_id, name, _)| (source_id, name))
        .collect();
    let ids: Vec<i64> = sql::get_live_names()?
        .into_iter()
        .filter(|(_, source_id, name)| {
            let simple = simplify_channel(name);
            let loose = loosen_channel(&simple);
            [exact_name(name), simple, loose].into_iter().any(|x| names.contains(&(*source_id, x)))
                || chosen.contains(&(*source_id, name.clone()))
        })
        .map(|(id, ..)| id)
        .collect();
    let mut channels: HashMap<(i64, String), Channel> = HashMap::new();
    for channel in ids.chunks(500).map(sql::get_channels_by_ids).collect::<Result<Vec<_>>>()?.into_iter().flatten() {
        let Some(link) = find_link(&channel)? else { continue };
        let key = (link.source_id, link.guide_id);
        if channels.get(&key).is_none_or(|x| is_better(&channel, x)) {
            channels.insert(key, channel);
        }
    }
    Ok(channels)
}

/// Favourites first, and then the order of the provider.
fn is_better(channel: &Channel, than: &Channel) -> bool {
    (channel.favorite, than.id) > (than.favorite, channel.id)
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
            Ok(true)
        })
        .unwrap();
        assert_eq!(guide.programmes, 2);
        assert_eq!(found[0].0, "bbc1.uk");
        assert_eq!(found[0].1.title, "Tom & Jerry's <Show>");
        assert_eq!(found[0].1.description, "A cat.");
        assert_eq!(found[1].1.title, "News");
        assert_eq!(found[1].1.start, found[0].1.stop);
        assert_eq!(guide.names, [("bbc one".to_string(), "bbc1.uk".to_string())]);
        assert_eq!(guide.channels, [("bbc1.uk".to_string(), "UK: BBC One HD".to_string())]);
    }

    #[test]
    fn knows_where_a_guide_is_from() {
        assert!(is_from("skykids.uk", "uk"));
        assert!(!is_from("skykids.uk", "nz"));
        assert!(is_from("astonvilla.epl", "nz"));
        assert!(is_from("bbcone.gb", "uk"));
    }
}
