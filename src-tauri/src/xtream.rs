use crate::library;
use crate::log;
use crate::refresh::{Cancelled, Step};
use crate::renamed;
use crate::media_type;
use crate::source_type;
use crate::sql;
use crate::sql::insert_season;
use crate::types::Channel;
use crate::types::ChannelPreserve;
use crate::guide::Programme;
use crate::types::Season;
use crate::types::Source;
use crate::titles::{parse_title, simplify};
use crate::types::XtreamStatus;
use crate::utils::get_client;
use crate::utils::get_user_agent_from_source;
use crate::utils::{check_channel_drop, check_missing_sections};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use chrono::NaiveDateTime;
use rusqlite::Transaction;
use serde::Deserialize;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;
use tokio::join;
use tokio::task::block_in_place;
use tokio::time::timeout;
use url::Url;

/// How many a playlist consists of.
const LISTS: u8 = 6;
/// In channels, films or shows.
const REPORT_EVERY: usize = 1000;
/// How much of a playlist has to be in the lists too before they replace it.
const MUST_MATCH: f64 = 0.9;
const GET_LIVE_STREAMS: &str = "get_live_streams";
const GET_VODS: &str = "get_vod_streams";
const GET_SERIES: &str = "get_series";
const GET_SERIES_INFO: &str = "get_series_info";
const GET_SERIES_CATEGORIES: &str = "get_series_categories";
const GET_LIVE_STREAM_CATEGORIES: &str = "get_live_categories";
const GET_VOD_CATEGORIES: &str = "get_vod_categories";
const GET_VOD_INFO: &str = "get_vod_info";
const GET_EPG: &str = "get_simple_data_table";
const DEFAULT_EXTENSION: &str = "ts";
const HLS_STREAM_EXTENSION: &str = "m3u8";
const NO_SEASON_NUMBER: i64 = -9999;
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
/// Someone is waiting for the channel they just clicked.
const LIMIT_TIMEOUT: Duration = Duration::from_secs(4);
const INFO_TIMEOUT: Duration = Duration::from_secs(12);
const LIST_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamStream {
    #[serde(default)]
    stream_id: serde_json::Value,
    name: Option<String>,
    #[serde(default)]
    category_id: serde_json::Value,
    stream_icon: Option<String>,
    #[serde(default)]
    series_id: serde_json::Value,
    cover: Option<String>,
    container_extension: Option<String>,
    #[serde(default)]
    tv_archive: serde_json::Value,
    /// Of films, in seconds since 1970.
    #[serde(default)]
    added: serde_json::Value,
    /// Of shows: whenever anything about them changed.
    #[serde(default)]
    last_modified: serde_json::Value,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamSeries {
    /// Left out or empty by some providers. The episodes say in which season they are too.
    #[serde(default)]
    seasons: Option<Vec<XtreamSeason>>,
    /// By season. A list of lists, or an empty one, with some providers.
    #[serde(default)]
    episodes: serde_json::Value,
}

/// Leaves out those that make no sense, instead of all of them.
fn read_episodes(episodes: serde_json::Value) -> Vec<XtreamEpisode> {
    let seasons: Vec<serde_json::Value> = match episodes {
        serde_json::Value::Object(seasons) => seasons.into_iter().map(|(_, x)| x).collect(),
        serde_json::Value::Array(seasons) => seasons,
        _ => Vec::new(),
    };
    let listed = seasons.into_iter().flat_map(|season| match season {
        serde_json::Value::Array(episodes) => episodes,
        other => vec![other],
    });
    listed.filter_map(|x| serde_json::from_value(x).ok()).collect()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamSeason {
    #[serde(default)]
    season_number: serde_json::Value,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    cover_tmdb: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamEpisode {
    id: serde_json::Value,
    #[serde(default)]
    title: String,
    #[serde(default = "get_usual_extension")]
    container_extension: String,
    #[serde(default)]
    episode_num: serde_json::Value,
    #[serde(default)]
    season: serde_json::Value,
    #[serde(default)]
    info: serde_json::Value,
}
fn get_usual_extension() -> String {
    "mp4".to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamEpisodeInfo {
    movie_image: Option<String>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamCategory {
    #[serde(default)]
    category_id: serde_json::Value,
    category_name: String,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamEPG {
    epg_listings: Vec<XtreamEPGItem>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct XtreamEPGItem {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    start_timestamp: serde_json::Value,
    #[serde(default)]
    stop_timestamp: serde_json::Value,
    #[serde(default)]
    has_archive: serde_json::Value,
    #[serde(default)]
    start: String,
    #[serde(default)]
    end: serde_json::Value,
}

/// The same source with its Xtream login. Links to a playlist often contain one, which gives
/// access to more than just the playlist.
pub fn with_login(mut source: Source) -> Option<Source> {
    if source.source_type == source_type::XTREAM {
        return Some(source);
    }
    if source.source_type != source_type::M3U_LINK {
        return None;
    }
    let mut url = Url::parse(source.url.as_ref()?).ok()?;
    let base = url.path().strip_suffix("/get.php")?.to_string();
    let get = |name| {
        let (_, value) = url.query_pairs().find(|(key, _)| key == name)?;
        Some(value.into_owned())
    };
    (source.username, source.password) = (Some(get("username")?), Some(get("password")?));
    url.set_path(&format!("{base}/player_api.php"));
    url.set_query(None);
    source.url = Some(url.to_string());
    Some(source)
}

/// The provider's number for a channel or film.
pub fn get_stream_id(channel: &Channel) -> Option<u64> {
    channel.stream_id.or_else(|| {
        let url = channel.url.as_ref()?.split('?').next()?;
        let (_, file) = url.rsplit_once('/')?;
        file.split('.').next()?.parse().ok()
    })
}

/// Asks the provider for more about something. The source should come from `with_login`.
async fn request<T: serde::de::DeserializeOwned>(
    mut source: Source,
    action: &str,
    parameter: Option<(&str, String)>,
    limit: Duration,
) -> Result<T> {
    let mut url = build_xtream_url(&mut source)?;
    let user_agent = get_user_agent_from_source(&source)?;
    if let Some((name, value)) = parameter {
        url.query_pairs_mut().append_pair(name, &value);
    }
    timeout(limit, get_xtream_http_data(url, action, &user_agent))
        .await
        .context("The provider took too long to answer")?
}

pub async fn get_live_streams<T: serde::de::DeserializeOwned>(source: &Source) -> Result<T> {
    let source = with_login(source.clone()).context("no login")?;
    request(source, GET_LIVE_STREAMS, None, LIST_TIMEOUT).await
}

pub async fn get_movie_info(source: Source, channel: &Channel) -> Result<serde_json::Value> {
    let source = with_login(source).context("no login")?;
    let id = get_stream_id(channel).context("no stream id")?.to_string();
    let mut response: serde_json::Value =
        request(source, GET_VOD_INFO, Some(("vod_id", id)), INFO_TIMEOUT).await?;
    // Some providers use other numbers in their playlists, which then belong to another film.
    if channel.stream_id.is_none() && !is_same_film(&channel.name, &response) {
        bail!("The provider describes another film");
    }
    Ok(response["info"].take())
}

fn is_same_film(name: &str, response: &serde_json::Value) -> bool {
    let (title, year) = parse_title(name);
    [&response["movie_data"]["name"], &response["info"]["name"]]
        .into_iter()
        .filter_map(serde_json::Value::as_str)
        .map(parse_title)
        .any(|(other, other_year)| {
            simplify(&title) == simplify(&other)
                && (year.is_none() || other_year.is_none() || year == other_year)
        })
}

pub async fn get_show_info(source: Source, channel: &Channel) -> Result<serde_json::Value> {
    let id = channel.url.clone().context("no series id")?;
    get_info(source, GET_SERIES_INFO, ("series_id", id)).await
}

async fn get_info(
    source: Source,
    action: &str,
    parameter: (&str, String),
) -> Result<serde_json::Value> {
    let mut response: serde_json::Value =
        request(source, action, Some(parameter), INFO_TIMEOUT).await?;
    Ok(response["info"].take())
}

/// Address of the whole TV guide, and the user agent to use for it.
pub fn get_guide_url(source: &Source) -> Result<(Url, String)> {
    let mut source = with_login(source.clone()).context("no login")?;
    let mut url = build_xtream_url(&mut source)?;
    let path = url.path().rsplit_once('/').context("Invalid URL")?.0.to_string();
    url.set_path(&format!("{path}/xmltv.php"));
    Ok((url, get_user_agent_from_source(&source)?))
}

pub fn build_xtream_url(source: &mut Source) -> Result<Url> {
    let mut url = Url::parse(&source.url.clone().context("Missing URL")?)?;
    let (base, _) = url.as_str().rsplit_once('/').context("Invalid URL")?;
    source.url_origin = Some(base.to_string());
    url.query_pairs_mut()
        .append_pair(
            "username",
            &source.username.clone().context("Missing username")?,
        )
        .append_pair(
            "password",
            &source.password.clone().context("Missing password")?,
        );
    Ok(url)
}

/// What to do with what the provider lists.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Saving {
    New,
    Refresh,
    /// Instead of a playlist from a link. Fails if that had much that isn't in these lists.
    Switch,
}

type List<T> = Result<Vec<T>>;

/// One kind, with its categories.
struct Section {
    kind: u8,
    name: &'static str,
    streams: List<XtreamStream>,
    categories: List<XtreamCategory>,
    /// How far saving is before this one, from 0 to 1.
    from: f64,
}

/// Tells `report` which lists have come in and how far saving them is. Every `report` is also a
/// chance to stop: when it fails, nothing is changed.
pub async fn get_xtream(
    mut source: Source,
    saving: Saving,
    report: impl Fn(Step) -> Result<()> + Send + Sync,
) -> Result<()> {
    let url = build_xtream_url(&mut source)?;
    let user_agent = get_user_agent_from_source(&source)?;
    let status = timeout(
        STATUS_TIMEOUT,
        fetch_json::<XtreamStatus>(url.clone(), &user_agent),
    )
    .await
    .context("Timed out while getting allowed formats")
    .flatten();
    let live_extension = match status {
        Ok(XtreamStatus { user_info, .. }) => {
            source.max_streams = read_limit(&user_info.max_connections);
            // A new one is saved with it.
            if let Some(id) = source.id {
                sql::set_max_streams(id, source.max_streams)?;
            }
            get_live_extension(user_info.allowed_output_formats)
        }
        Err(e) => {
            log::log(format!("{:?}", e));
            DEFAULT_EXTENSION.to_string()
        }
    };
    let lists = Lists { url: &url, user_agent: &user_agent, received: AtomicU8::new(0), report: &report };
    report(Step::Lists { received: 0, total: LISTS })?;
    let (live, live_cats, vods, vods_cats, series, series_cats) = join!(
        lists.get::<XtreamStream>(GET_LIVE_STREAMS),
        lists.get::<XtreamCategory>(GET_LIVE_STREAM_CATEGORIES),
        lists.get::<XtreamStream>(GET_VODS),
        lists.get::<XtreamCategory>(GET_VOD_CATEGORIES),
        lists.get::<XtreamStream>(GET_SERIES),
        lists.get::<XtreamCategory>(GET_SERIES_CATEGORIES),
    );
    let sections = [
        Section { kind: media_type::LIVESTREAM, name: "live", streams: live, categories: live_cats, from: 0.1 },
        Section { kind: media_type::MOVIE, name: "vods", streams: vods, categories: vods_cats, from: 0.25 },
        Section { kind: media_type::SERIE, name: "series", streams: series, categories: series_cats, from: 0.8 },
    ];
    block_in_place(|| save(source, saving, sections, &live_extension, report))
}

fn save(
    mut source: Source,
    saving: Saving,
    sections: [Section; 3],
    live_extension: &str,
    report: impl Fn(Step) -> Result<()>,
) -> Result<()> {
    report(Step::Saving { part: 0.0 })?;
    let mut sql = sql::get_conn()?;
    let tx = sql.transaction()?;
    let mut preserved: Vec<ChannelPreserve> = Vec::new();
    let mut episodes = Vec::new();
    let mut counts_before: HashMap<u8, usize> = HashMap::new();
    let mut names_before = HashMap::new();
    if saving != Saving::New {
        let source_id = source.id.context("no source id")?;
        counts_before = sql::count_channels_by_media_type(&tx, source_id)?;
        if saving == Saving::Switch {
            names_before = sql::get_names(&tx, source_id)?;
        }
        preserved = sql::get_preserve(&tx, source_id, false)?;
        episodes = sql::get_marked_episodes(&tx, source_id)?;
        sql::wipe(&tx, source_id)?;
    } else {
        source.id = Some(sql::create_or_find_source_by_name(&tx, &source)?);
    }
    let source_id = source.id.context("no source id")?;
    let ends = [sections[1].from, sections[2].from, 0.95];
    let mut errors = Vec::new();
    for (section, end) in sections.into_iter().zip(ends) {
        let Section { kind, name, streams, categories, from } = section;
        let extension =
            if kind == media_type::LIVESTREAM { live_extension } else { DEFAULT_EXTENSION };
        let result = streams.and_then(|streams| {
            process_xtream(&tx, streams, categories?, &source, kind, extension, |part| {
                report(Step::Saving { part: from + (end - from) * part })
            })
        });
        match result {
            Err(e) if e.is::<Cancelled>() => return Err(e),
            Err(e) => {
                let e = e.context(format!("Failed to process {name}"));
                log::log(format!("{e:?}"));
                errors.push(format!("{e:?}"));
            }
            Ok(()) => {}
        }
    }
    if errors.len() > 2 || (saving == Saving::Switch && !errors.is_empty()) {
        bail!("Too many Xtream requests failed\n\n{}", errors.join("\n\n"));
    }
    library::label_groups(&tx, source_id)?;
    if saving != Saving::New {
        let counts_after = sql::count_channels_by_media_type(&tx, source_id)?;
        check_missing_sections(&counts_before, &counts_after)
            .and_then(|_| check_channel_drop(&counts_before, &counts_after))
            .map_err(|e| anyhow!("{e}\n\n{}", errors.join("\n\n")))?;
        if saving == Saving::Switch {
            check_same_names(&names_before, &sql::get_names(&tx, source_id)?)?;
            sql::make_login(&tx, &source)?;
        }
        renamed::carry_over(&tx, source_id, &mut preserved, &mut episodes)?;
        sql::restore_preserve(&tx, source_id, preserved)?;
        sql::restore_marked_episodes(&tx, source_id, episodes)?;
    }
    report(Step::Saving { part: 0.95 })?;
    sql::analyze(&tx)?;
    tx.commit()?;
    Ok(())
}

fn check_same_names(
    before: &HashMap<u8, HashSet<String>>,
    after: &HashMap<u8, HashSet<String>>,
) -> Result<()> {
    for (kind, names) in before {
        let found = after.get(kind).map_or(0, |x| names.intersection(x).count());
        if (found as f64) < names.len() as f64 * MUST_MATCH {
            bail!("Only {found} of {} are in the lists too (kind {kind})", names.len());
        }
    }
    Ok(())
}

/// Counts the lists that make up a playlist while they come in.
struct Lists<'a, F: Fn(Step) -> Result<()>> {
    url: &'a Url,
    user_agent: &'a String,
    received: AtomicU8,
    report: &'a F,
}

impl<F: Fn(Step) -> Result<()>> Lists<'_, F> {
    async fn get<T: serde::de::DeserializeOwned>(&self, action: &str) -> Result<Vec<T>> {
        let list = get_xtream_http_data(self.url.clone(), action, self.user_agent).await;
        let received = self.received.fetch_add(1, Ordering::Relaxed) + 1;
        (self.report)(Step::Lists { received, total: LISTS })?;
        list
    }
}

async fn get_xtream_http_data<T>(mut url: Url, action: &str, user_agent: &String) -> Result<T>
where
    T: serde::de::DeserializeOwned,
{
    url.query_pairs_mut().append_pair("action", action);
    fetch_json(url, user_agent).await
}

async fn fetch_json<T>(url: Url, user_agent: &String) -> Result<T>
where
    T: serde::de::DeserializeOwned,
{
    let response = get_client(user_agent)?.get(url).send().await.map_err(|e| e.without_url())?;
    if !response.status().is_success() {
        bail!("Xtream request failed, status: {}", response.status());
    }
    let data = response.json::<T>().await.map_err(|e| e.without_url())?;
    Ok(data)
}

fn process_xtream(
    tx: &Transaction,
    streams: Vec<XtreamStream>,
    cats: Vec<XtreamCategory>,
    source: &Source,
    stream_type: u8,
    default_extension: &str,
    report: impl Fn(f64) -> Result<()>,
) -> Result<()> {
    let cats: HashMap<String, String> = cats
        .into_iter()
        .filter_map(|f| {
            let category_id = get_serde_json_string(&f.category_id);
            category_id.map(|cid| (cid, f.category_name))
        })
        .collect();
    let mut groups: HashMap<String, i64> = HashMap::new();
    let count = streams.len();
    let added = get_added(&streams, stream_type);
    for (place, (live, added)) in streams.into_iter().zip(added).enumerate() {
        if place % REPORT_EVERY == 0 {
            report(place as f64 / count as f64)?;
        }
        let category_name = get_cat_name(&cats, get_serde_json_string(&live.category_id));
        convert_xtream_live_to_channel(
            live,
            &source,
            stream_type.clone(),
            category_name,
            default_extension,
        )
        .and_then(|mut channel| {
            sql::set_channel_group_id(&mut groups, &mut channel, &tx, source.id.as_ref().unwrap())
                .unwrap_or_else(|e| log::log(format!("{:?}", e)));
            sql::insert_channel(&tx, channel)?;
            if let Some(added) = added {
                sql::set_added(tx, added)?;
            }
            Ok(())
        })
        .unwrap_or_else(|e| log::log(format!("{:?}", e)));
    }
    Ok(())
}

/// When each film or show was added, as far as the provider says. Of shows it only says when they last changed, which is also
/// when something was corrected. But they are numbered in the order they came, so a show was there before anything that
/// happened to the ones with a higher number.
fn get_added(streams: &[XtreamStream], kind: u8) -> Vec<Option<i64>> {
    let read = |value| get_serde_json_u64(value).filter(|x| *x > 0);
    let to_time = |x: Option<u64>| x.map(|x| x as i64);
    if kind == media_type::MOVIE {
        return streams.iter().map(|x| to_time(read(&x.added))).collect();
    }
    let mut added = vec![None; streams.len()];
    if kind == media_type::SERIE {
        let mut numbered: Vec<(u64, usize)> =
            streams.iter().enumerate().filter_map(|(place, x)| Some((read(&x.series_id)?, place))).collect();
        numbered.sort_unstable_by(|a, b| b.cmp(a));
        let mut earliest: Option<u64> = None;
        for (_, place) in numbered {
            let changed = read(&streams[place].last_modified);
            earliest = [earliest, changed].into_iter().flatten().min();
            added[place] = to_time(earliest);
        }
    }
    added
}

#[cfg(test)]
mod test_added {
    use super::*;
    use serde_json::json;

    fn read(streams: serde_json::Value) -> Vec<XtreamStream> {
        serde_json::from_value(streams).unwrap()
    }

    #[test]
    fn films_have_a_date() {
        let films = read(json!([{"stream_id": 1, "added": "1700000000"}, {"stream_id": 2, "added": 0}, {"stream_id": 3}]));
        assert_eq!(get_added(&films, media_type::MOVIE), [Some(1700000000), None, None]);
        assert_eq!(get_added(&films, media_type::LIVESTREAM), [None, None, None]);
    }

    #[test]
    fn corrected_shows_are_not_new() {
        let shows = read(json!([
            {"series_id": 10, "last_modified": "900"},
            {"series_id": "30", "last_modified": "800"},
            {"series_id": 20, "last_modified": "500"},
            {"series_id": 25},
            {"series_id": 5, "last_modified": "100"},
        ]));
        assert_eq!(get_added(&shows, media_type::SERIE), [Some(500), Some(800), Some(500), Some(800), Some(100)]);
    }
}

fn get_cat_name(cats: &HashMap<String, String>, category_id: Option<String>) -> Option<String> {
    if category_id.is_none() {
        return None;
    }
    return cats.get(&category_id.unwrap()).map(|t| t.to_string());
}

fn convert_xtream_live_to_channel(
    stream: XtreamStream,
    source: &Source,
    stream_type: u8,
    category_name: Option<String>,
    default_extension: &str,
) -> Result<Channel> {
    let stream_id = get_serde_json_u64(&stream.stream_id);
    Ok(Channel {
        id: None,
        group: category_name.map(|x| x.trim().to_string()),
        image: stream
            .stream_icon
            .or(stream.cover)
            .map(|x| x.trim().to_string()),
        media_type: stream_type.clone(),
        name: stream.name.context("No name")?.trim().to_string(),
        source_id: source.id,
        url: if stream_type == media_type::SERIE {
            get_serde_json_string(&stream.series_id)
        } else {
            Some(get_url(
                stream_id.context("missing stream id")?.to_string(),
                source,
                stream_type,
                stream
                    .container_extension
                    .as_deref()
                    .unwrap_or(default_extension),
            )?)
        },
        stream_id,
        favorite: false,
        group_id: None,
        series_id: None,
        tv_archive: get_serde_json_u64(&stream.tv_archive).map(|x| x == 1),
        season_id: None,
        episode_num: None,
        hidden: Some(false),
    })
}

fn get_live_extension(formats: serde_json::Value) -> String {
    let formats: Vec<String> = serde_json::from_value(formats).unwrap_or_default();
    for extension in [DEFAULT_EXTENSION, HLS_STREAM_EXTENSION] {
        if formats.iter().any(|f| f == extension) {
            return extension.to_string();
        }
    }
    formats
        .into_iter()
        .next()
        .unwrap_or(DEFAULT_EXTENSION.to_string())
}

fn get_url(stream_id: String, source: &Source, stream_type: u8, extension: &str) -> Result<String> {
    Ok(format!(
        "{}/{}/{}/{}/{}.{}",
        source.url_origin.clone().unwrap(),
        get_media_type_string(stream_type)?,
        source.username.clone().unwrap(),
        source.password.clone().unwrap(),
        stream_id,
        extension
    ))
}

fn get_media_type_string(stream_type: u8) -> Result<String> {
    match stream_type {
        media_type::LIVESTREAM => Ok("live".to_string()),
        media_type::MOVIE => Ok("movie".to_string()),
        media_type::SERIE => Ok("series".to_string()),
        _ => Err(anyhow!("Invalid stream_type")),
    }
}

pub async fn get_episodes(channel: Channel) -> Result<()> {
    let series_id: u64 = channel.url.as_ref().context("no url")?.parse()?;
    let source_id = channel.source_id.context("no source id")?;
    if sql::has_all_episodes(series_id, source_id).unwrap_or_else(|e| {
        log::log(format!("{:?}", e));
        false
    }) {
        return Ok(());
    }
    match fetch_episodes(channel, series_id).await {
        // The ones that were watched are always there.
        Err(e) if sql::series_has_episodes(series_id, source_id)? => {
            log::log(format!("Not all episodes: {e:?}"));
            Ok(())
        }
        result => result,
    }
}

async fn fetch_episodes(channel: Channel, series_id: u64) -> Result<()> {
    let mut source = sql::get_source_from_id(channel.source_id.context("no source id")?)?;
    let mut url = build_xtream_url(&mut source)?;
    let user_agent = get_user_agent_from_source(&source)?;
    url.query_pairs_mut()
        .append_pair("series_id", &series_id.to_string());
    let series =
        get_xtream_http_data::<XtreamSeries>(url, GET_SERIES_INFO, &user_agent).await?;
    let mut episodes = read_episodes(series.episodes);
    if episodes.is_empty() {
        // Not remembered as all there is, so it's asked again the next time.
        return Ok(());
    }
    let seasons: HashMap<i64, XtreamSeason> = series
        .seasons
        .unwrap_or_default()
        .iter()
        .filter_map(|x| get_serde_json_i64(&x.season_number).map(|y| (y, x.clone())))
        .collect();
    episodes.sort_by(|a, b| {
        get_serde_json_u64(&a.season)
            .cmp(&get_serde_json_u64(&b.season))
            .then_with(|| {
                get_serde_json_u64(&a.episode_num).cmp(&get_serde_json_u64(&b.episode_num))
            })
    });
    insert_episodes(&source, seasons, episodes, series_id, channel.image)?;
    Ok(())
}

fn insert_episodes(
    source: &Source,
    seasons: HashMap<i64, XtreamSeason>,
    episodes: Vec<XtreamEpisode>,
    series_id: u64,
    default_season_image: Option<String>,
) -> Result<()> {
    let mut seasons_db: HashMap<i64, i64> = HashMap::new();
    let source_id = source.id.context("no source id")?;
    sql::do_tx(|tx| {
        let before = sql::get_episode_ids(tx, series_id, source_id)?;
        for episode in episodes {
            match insert_episode(
                episode.clone(),
                source,
                tx,
                &mut seasons_db,
                &seasons,
                series_id,
                default_season_image.clone(),
            )
            .with_context(|| format!("Failed to insert episode {:?}", episode))
            {
                Ok(_) => (),
                Err(e) => {
                    log::log(format!("{:?}", e));
                    continue;
                }
            }
        }
        sql::finish_episodes(tx, series_id, source_id, &before)
    })
}

fn insert_episode(
    episode: XtreamEpisode,
    source: &Source,
    tx: &Transaction,
    seasons_db: &mut HashMap<i64, i64>,
    seasons: &HashMap<i64, XtreamSeason>,
    series_id: u64,
    default_season_image: Option<String>,
) -> Result<()> {
    let season_number = get_serde_json_i64(&episode.season).unwrap_or(NO_SEASON_NUMBER);
    let season_id = seasons_db.get(&season_number);
    let season_id: i64 = match season_id {
        Some(s) => s.clone(),
        None => {
            let season = seasons
                .get(&season_number)
                .and_then(|f| {
                    xtream_season_to_season(f.clone(), source.id.unwrap(), series_id)
                        .with_context(|| "Failed to convert XtreamSeason to Season")
                        .inspect_err(|e| log::log(format!("{}", e)))
                        .ok()
                })
                .unwrap_or_else(|| {
                    create_makeshift_season(
                        season_number,
                        series_id,
                        source.id.unwrap(),
                        default_season_image,
                    )
                });
            let id = insert_season(tx, season)?;
            seasons_db.insert(season_number, id);
            id
        }
    };
    let episode = episode_to_channel(episode, &source, series_id, season_id)?;
    sql::insert_channel(&tx, episode)?;
    Ok(())
}

fn create_makeshift_season(
    number: i64,
    series_id: u64,
    source_id: i64,
    image: Option<String>,
) -> Season {
    Season {
        name: match number == NO_SEASON_NUMBER {
            true => "Uncategorized".to_string(),
            false => format!("Season {number}"),
        },
        series_id,
        season_number: number,
        source_id,
        image,
        ..Default::default()
    }
}

fn get_serde_json_string(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(|cid| cid.to_string())
        .or_else(|| value.as_u64().map(|cid| cid.to_string()))
        .map(|cid| cid.trim().to_string())
}

pub fn get_serde_json_u64(value: &serde_json::Value) -> Option<u64> {
    value
        .as_str()
        .and_then(|val| val.trim().parse::<u64>().ok())
        .or_else(|| value.as_u64())
}

fn get_serde_json_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_str()
        .and_then(|val| val.trim().parse::<i64>().ok())
        .or_else(|| value.as_i64())
}

fn xtream_season_to_season(season: XtreamSeason, source_id: i64, series_id: u64) -> Result<Season> {
    let season_number = get_serde_json_i64(&season.season_number).context("no season number")?;
    Ok(Season {
        season_number,
        series_id,
        source_id,
        image: season.cover_tmdb.or(season.cover).or(season.overview),
        name: format!("Season {season_number}"),
        ..Default::default()
    })
}

fn episode_to_channel(
    episode: XtreamEpisode,
    source: &Source,
    series_id: u64,
    season_id: i64,
) -> Result<Channel> {
    Ok(Channel {
        id: None,
        group: None,
        image: serde_json::from_value::<XtreamEpisodeInfo>(episode.info)
            .map(|e| e.movie_image)
            .unwrap_or_default(),
        media_type: media_type::MOVIE,
        name: episode.title.trim().to_string(),
        source_id: source.id,
        url: Some(get_url(
            get_serde_json_string(&episode.id).context("no id")?,
            &source,
            media_type::SERIE,
            &episode.container_extension,
        )?),
        series_id: Some(series_id),
        episode_num: get_serde_json_i64(&episode.episode_num),
        season_id: Some(season_id),
        stream_id: None,
        group_id: None,
        favorite: false,
        tv_archive: None,
        hidden: Some(false),
    })
}

/// A programme in the provider's own list of a channel.
#[derive(Debug, Clone)]
pub struct Listing {
    pub programme: Programme,
    /// When it starts on the provider's own clock, which can be in another country.
    pub clock: i64,
    /// It can be watched again.
    pub archive: bool,
}

/// What a channel showed in the last days, and what comes next.
pub async fn get_listings(channel: &Channel) -> Result<Vec<Listing>> {
    let source = sql::get_source_from_id(channel.source_id.context("no source id")?)?;
    let source = with_login(source).context("This source has no TV guide")?;
    let stream_id = get_stream_id(channel).context("No stream id")?.to_string();
    let epg: XtreamEPG = request(source, GET_EPG, Some(("stream_id", stream_id)), INFO_TIMEOUT).await?;
    // One that makes no sense shouldn't hide the others.
    Ok(epg.epg_listings.iter().filter_map(read_listing).collect())
}

fn read_listing(item: &XtreamEPGItem) -> Option<Listing> {
    let clock = parse_clock(&item.start)?;
    let start = get_serde_json_i64(&item.start_timestamp)?;
    let stop = get_serde_json_i64(&item.stop_timestamp)
        .or_else(|| Some(start + parse_clock(item.end.as_str()?)? - clock))
        .filter(|stop| *stop > start)?;
    let read = |x: &str| String::from_utf8(BASE64_STANDARD.decode(x).ok()?).ok();
    Some(Listing {
        programme: Programme {
            title: read(&item.title)?.trim().to_string(),
            description: read(&item.description).unwrap_or_default().trim().to_string(),
            start,
            stop,
        },
        clock,
        archive: get_serde_json_i64(&item.has_archive) == Some(1),
    })
}

fn parse_clock(time: &str) -> Option<i64> {
    Some(NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M:%S").ok()?.and_utc().timestamp())
}

/// Where the provider is, with the name and password.
pub fn get_origin(source: Source) -> Result<(Url, String, String)> {
    let mut source = with_login(source).context("This source has no login")?;
    build_xtream_url(&mut source)?;
    let origin = Url::parse(&source.url_origin.context("no origin")?)?;
    Ok((origin, source.username.context("no username")?, source.password.context("no password")?))
}

/// How many streams the provider allows at a time, if it says so.
pub async fn get_stream_limit(source_id: i64) -> Result<Option<u8>> {
    let source = sql::get_source_from_id(source_id)?;
    if source.max_streams.is_some() || with_login(source.clone()).is_none() {
        return Ok(source.max_streams);
    }
    let subscription = timeout(LIMIT_TIMEOUT, get_subscription(source_id))
        .await
        .context("Timed out while asking how many streams are allowed")??;
    Ok(subscription.streams)
}

/// Zero means that there is no limit.
fn read_limit(value: &serde_json::Value) -> Option<u8> {
    get_serde_json_u64(value).filter(|x| *x > 0).map(|x| x.try_into().unwrap_or(u8::MAX))
}

/// What the provider says about the login. Matches `Subscription` in source.ts
#[derive(Serialize)]
pub struct Subscription {
    /// Since 1970.
    pub expires: Option<i64>,
    /// At a time.
    streams: Option<u8>,
}

/// Also remembers how many streams are allowed.
pub async fn get_subscription(source_id: i64) -> Result<Subscription> {
    let mut source = with_login(sql::get_source_from_id(source_id)?).context("This source has no login")?;
    let url = build_xtream_url(&mut source)?;
    let user_agent = get_user_agent_from_source(&source)?;
    let status = timeout(STATUS_TIMEOUT, fetch_json::<XtreamStatus>(url, &user_agent))
        .await
        .context("Timed out while asking about the subscription")??;
    let streams = read_limit(&status.user_info.max_connections);
    sql::set_max_streams(source_id, streams)?;
    Ok(Subscription { expires: get_serde_json_i64(&status.user_info.exp_date), streams })
}

#[cfg(test)]
mod test_xtream {
    use super::{get_guide_url, get_live_extension, get_stream_id, with_login};
    use crate::{
        source_type,
        types::{Channel, Source},
    };
    use serde_json::json;

    fn playlist(url: &str) -> Source {
        serde_json::from_value::<Source>(json!({
            "name": "Test", "url": url, "source_type": source_type::M3U_LINK, "enabled": true
        }))
        .unwrap()
    }

    #[test]
    fn finds_the_login_in_a_playlist_link() {
        let link = "http://host.test:80/tv/get.php?username=me&password=a%26b&type=m3u_plus";
        let source = with_login(playlist(link)).unwrap();
        assert_eq!(source.username.as_deref(), Some("me"));
        assert_eq!(source.password.as_deref(), Some("a&b"));
        assert_eq!(source.url.as_deref(), Some("http://host.test/tv/player_api.php"));
        let (guide, _) = get_guide_url(&playlist(link)).unwrap();
        assert_eq!(
            guide.as_str(),
            "http://host.test/tv/xmltv.php?username=me&password=a%26b"
        );
        assert!(with_login(playlist("http://host.test/list.m3u?username=me")).is_none());
    }

    #[test]
    fn reads_what_was_on_earlier() {
        let read = |archive| {
            let item = serde_json::from_value(json!({
                "id": "1", "title": "TmV3cw==", "description": "", "start": "2026-12-28 22:00:00", "end": "2026-12-28 23:00:00",
                "start_timestamp": "1798491600", "now_playing": 0, "has_archive": archive
            }));
            super::read_listing(&item.unwrap()).unwrap()
        };
        let listing = read(json!(1));
        assert_eq!(listing.programme.title, "News");
        assert_eq!(listing.programme.stop, listing.programme.start + 3600);
        assert!(listing.archive && read(json!("1")).archive && !read(json!(0)).archive);
        // This provider's clock is an hour ahead.
        assert_eq!(listing.clock - listing.programme.start, 3600);
    }

    #[test]
    fn finds_the_number_of_a_channel() {
        let mut channel: Channel = serde_json::from_value(json!({
            "name": "One", "url": "http://host.test/live/a/b/123.ts", "media_type": 0, "favorite": false
        }))
        .unwrap();
        assert_eq!(get_stream_id(&channel), Some(123));
        channel.url = Some("http://host.test/play/abc".into());
        assert_eq!(get_stream_id(&channel), None);
    }

    #[test]
    fn reads_every_kind_of_episode_list() {
        let count = |json| super::read_episodes(json).len();
        let one = json!({"id": "1", "title": "Pilot", "container_extension": "mkv", "season": 1});
        assert_eq!(count(json!({"1": [one, one], "2": [one]})), 3);
        assert_eq!(count(json!([[one], [one, {"title": "no id"}]])), 2);
        assert_eq!(count(json!([])), 0);
        assert_eq!(count(json!(null)), 0);
    }

    #[test]
    fn notices_another_film() {
        let same = |name, response| super::is_same_film(name, &response);
        assert!(same("Heat - 1995", json!({"movie_data": {"name": "Heat (1995)"}})));
        assert!(same("Heat - 1995", json!({"movie_data": {"name": "Heat"}})));
        assert!(!same("Heat - 1995", json!({"movie_data": {"name": "Heat (1986)"}})));
        assert!(!same("Heat - 1995", json!({"movie_data": {"name": "Jaws"}, "info": {}})));
        assert!(!same("Heat - 1995", json!({"info": []})));
    }

    #[test]
    fn reads_how_many_streams_are_allowed() {
        use serde_json::json;
        assert_eq!(super::read_limit(&json!("2")), Some(2));
        assert_eq!(super::read_limit(&json!(3)), Some(3));
        for none in [json!("0"), json!(0), json!(null), json!("")] {
            assert_eq!(super::read_limit(&none), None);
        }
    }

    #[test]
    fn test_get_live_extension() {
        assert_eq!(get_live_extension(json!(["m3u8", "ts", "rtmp"])), "ts");
        assert_eq!(get_live_extension(json!(["rtmp", "m3u8"])), "m3u8");
        assert_eq!(get_live_extension(json!(["mp4"])), "mp4");
        assert_eq!(get_live_extension(json!([])), "ts");
        assert_eq!(get_live_extension(json!(null)), "ts");
    }
}
