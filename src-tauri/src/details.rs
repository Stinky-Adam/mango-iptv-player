//! Descriptions, ratings, casts and artwork of films and shows. The provider's own information
//! comes first, or TMDB's if the user chose that (tmdb.rs). What it leaves out is added from Cinemeta, a free database based on IMDb.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::Utc;
use reqwest::Client;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::{
    age::{self, Age},
    cache, edits, log, media_type, source_type, sql,
    titles::{parse_title, simplify},
    tmdb::{self, Artwork},
    types::Channel,
    xtream,
};

pub const CINEMETA: &str = "https://v3-cinemeta.strem.io";
const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_PICTURE: usize = 20 * 1024 * 1024;
const KEEP_FOR: i64 = 30 * 24 * 60 * 60;
/// New films may still be added to the database.
const KEEP_NOTHING_FOR: i64 = 2 * 24 * 60 * 60;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub title: String,
    pub year: Option<String>,
    pub description: Option<String>,
    pub rating: Option<String>,
    /// Otherwise the rating is the provider's.
    pub rating_from_imdb: bool,
    /// Only when the provider says it, see age.rs.
    pub age: Option<Age>,
    pub minutes: Option<i64>,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub directors: Vec<String>,
    pub country: Option<String>,
    pub awards: Option<String>,
    /// Only for shows is this needed: playlists have pictures of episodes instead.
    pub poster: Option<String>,
    pub background: Option<String>,
    /// The title as a picture with a transparent background.
    pub logo: Option<String>,
    /// Id of a YouTube video.
    pub trailer: Option<String>,
    pub imdb_id: Option<String>,
    /// TMDB's number of it.
    pub tmdb: Option<i64>,
    pub episodes: Vec<EpisodeDetails>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EpisodeDetails {
    pub season: i64,
    pub episode: i64,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub released: Option<String>,
}

fn get_kind(media_type: u8) -> Result<&'static str> {
    match media_type {
        media_type::MOVIE => Ok("movie"),
        media_type::SERIE => Ok("series"),
        _ => bail!("Only films and shows have details"),
    }
}

/// Only the poster, which takes a single small request.
pub async fn get_poster(channel: Channel) -> Result<Option<String>> {
    let kind = get_kind(channel.media_type)?;
    if let Some(id) = edits::get_imdb_id(&channel) {
        return Ok(get_chosen(kind, &id).await?.poster);
    }
    let key = format!("poster:{kind}:{}", channel.name);
    if let Some(saved) = load(&key)? {
        return Ok(saved.poster);
    }
    let (title, year) = parse_title(&channel.name);
    let found = search_database(&get_client(CINEMETA)?, kind, &title, year).await?;
    let details = found.as_ref().map(read_database).unwrap_or_default();
    save(&key, &details);
    Ok(details.poster)
}

#[derive(Debug, Serialize)]
pub struct Rating {
    rating: String,
    from_imdb: bool,
}

/// Only the rating, the same as in `get_details`. The provider is only asked about what isn't on
/// IMDb, as lists show many films at once.
pub async fn get_rating(channel: Channel) -> Result<Option<Rating>> {
    let kind = get_kind(channel.media_type)?;
    if let Some(id) = edits::get_imdb_id(&channel) {
        return Ok(get_chosen(kind, &id).await?.rating.map(|rating| Rating { rating, from_imdb: true }));
    }
    let key = format!("rating:{kind}:{}", channel.name);
    let saved = match load(&format!("{kind}:{}", channel.name))? {
        Some(details) => Some(details),
        None => load(&key)?,
    };
    let details = match saved {
        Some(details) => details,
        None => {
            let (title, year) = parse_title(&channel.name);
            let mut found = get_from_database(kind, &title, year).await?;
            if found.rating.is_none() {
                found = get_from_provider(&channel).await.unwrap_or_else(|e| {
                    log::log(format!("No rating from the provider: {e:#}"));
                    Details::default()
                });
            }
            // Without the id it's looked up again sooner, as IMDb may have a rating by then.
            let details = Details {
                imdb_id: found.imdb_id,
                rating: found.rating,
                rating_from_imdb: found.rating_from_imdb,
                ..Default::default()
            };
            save(&key, &details);
            details
        }
    };
    let from_imdb = details.rating_from_imdb;
    Ok(details.rating.map(|rating| Rating { rating, from_imdb }))
}

pub async fn get_details(channel: Channel) -> Result<Details> {
    if let Some(details) = get_from_tmdb(&channel).await? {
        return Ok(details);
    }
    get_from_provider_first(channel).await
}

/// Nothing if the user chose the provider, or it isn't there.
async fn get_from_tmdb(channel: &Channel) -> Result<Option<Details>> {
    if !tmdb::is_chosen() {
        return Ok(None);
    }
    let kind = get_kind(channel.media_type)?;
    let chosen = edits::get_imdb_id(channel);
    let key = format!("tmdb:{kind}:{}", chosen.as_ref().unwrap_or(&channel.name));
    if let Some(saved) = load(&key)? {
        return Ok(Some(saved));
    }
    let (title, year) = parse_title(&channel.name);
    let known = match &chosen {
        Some(id) => get_chosen(kind, id).await,
        None => get_from_database(kind, &title, year).await.map(|x| Details { title: title.clone(), ..x }),
    };
    // Then it's looked up again the next time.
    let failed = known.is_err();
    let known = known.unwrap_or(Details { title, ..Default::default() });
    let series = channel.media_type == media_type::SERIE;
    match tmdb::get_details(series, known.tmdb, &known.title, year).await {
        Ok(Some(found)) => {
            let mut details = prefer(found, known);
            if details.rating.is_none() {
                // The same as on the cover.
                details.rating = get_rating(channel.clone()).await.ok().flatten().map(|x| x.rating);
            }
            if !failed {
                save(&key, &details);
            }
            Ok(Some(details))
        }
        Ok(None) => Ok(None),
        Err(e) => {
            log::log(format!("No details from TMDB: {e:#}"));
            Ok(None)
        }
    }
}

/// Wide, for the cards. Never from the provider, which refuses a whole row at once.
pub async fn get_artwork(channel: Channel, number: Option<i64>) -> Result<Artwork> {
    let series = channel.media_type == media_type::SERIE;
    if number.is_some() {
        return tmdb::get_artwork(series, number).await;
    }
    let details = match get_from_tmdb(&channel).await? {
        Some(details) => details,
        None => get_known(&channel).await?,
    };
    let artwork = tmdb::get_artwork(series, details.tmdb).await?;
    let year = details.year.as_deref().and_then(|x| x.get(..4));
    let about: Vec<&str> = year.into_iter().chain(details.genres.first().map(String::as_str)).collect();
    Ok(Artwork {
        about: Some(about.join(" · ")).filter(|x| !x.is_empty()),
        picture: artwork.picture.or(details.background),
        logo: artwork.logo.or(details.logo),
        ..artwork
    })
}

/// Only what Cinemeta has.
async fn get_known(channel: &Channel) -> Result<Details> {
    let kind = get_kind(channel.media_type)?;
    if let Some(id) = edits::get_imdb_id(channel) {
        return get_chosen(kind, &id).await;
    }
    let key = format!("known:{kind}:{}", channel.name);
    if let Some(saved) = load(&key)? {
        return Ok(saved);
    }
    let (title, year) = parse_title(&channel.name);
    let details = get_from_database(kind, &title, year).await?;
    save(&key, &details);
    Ok(details)
}

/// TMDB's, completed with Cinemeta's. That one has the rating of IMDb, the episodes, and how long a show ran.
fn prefer(found: Details, known: Details) -> Details {
    let either = |a: Vec<String>, b: Vec<String>| if a.is_empty() { b } else { a };
    Details {
        // Cinemeta's is sometimes another one than in its own list.
        year: known.year.clone().filter(|x| x.contains('–')).or(found.year).or(known.year),
        description: found.description.or(known.description),
        minutes: found.minutes.or(known.minutes),
        genres: either(found.genres, known.genres),
        cast: either(found.cast, known.cast),
        directors: either(found.directors, known.directors),
        country: known.country.or(found.country),
        poster: found.poster.or(known.poster),
        background: found.background.or(known.background),
        logo: found.logo.or(known.logo),
        trailer: found.trailer.or(known.trailer),
        imdb_id: known.imdb_id.or(found.imdb_id),
        tmdb: known.tmdb.or(found.tmdb),
        ..known
    }
}

async fn get_from_provider_first(channel: Channel) -> Result<Details> {
    let kind = get_kind(channel.media_type)?;
    if let Some(id) = edits::get_imdb_id(&channel) {
        return get_chosen(kind, &id).await;
    }
    let key = format!("{kind}:{}", channel.name);
    if let Some(saved) = load(&key)? {
        return Ok(saved);
    }
    let (title, year) = parse_title(&channel.name);
    let (provided, found) = tokio::join!(
        get_from_provider(&channel),
        get_from_database(kind, &title, year)
    );
    let failed = found.is_err();
    let provided = provided.unwrap_or_else(|e| {
        log::log(format!("No details from the provider: {e:#}"));
        Details::default()
    });
    let found = found.unwrap_or_else(|e| {
        log::log(format!("No details from the database: {e:#}"));
        Details::default()
    });
    let mut details = merge(provided, found);
    details.title = title;
    details.year = details.year.or(year.map(|year| year.to_string()));
    if !failed {
        save(&key, &details);
    }
    Ok(details)
}

fn merge(provided: Details, found: Details) -> Details {
    let either = |a: Vec<String>, b: Vec<String>| if a.is_empty() { b } else { a };
    Details {
        title: provided.title,
        // IMDb is the more precise one here, and its artwork has no text on it.
        rating_from_imdb: found.rating.is_some(),
        rating: found.rating.or(provided.rating),
        age: provided.age,
        year: found.year.or(provided.year),
        background: found.background.or(provided.background),
        genres: either(found.genres, provided.genres),
        description: provided.description.or(found.description),
        minutes: provided.minutes.or(found.minutes),
        cast: either(provided.cast, found.cast),
        directors: either(provided.directors, found.directors),
        country: provided.country.or(found.country),
        awards: found.awards,
        poster: found.poster,
        logo: found.logo,
        trailer: provided.trailer.or(found.trailer),
        imdb_id: found.imdb_id,
        tmdb: found.tmdb,
        episodes: found.episodes,
    }
}

pub(crate) fn load(key: &str) -> Result<Option<Details>> {
    let conn = cache::get_details()?;
    let saved: Option<(String, i64)> = conn
        .prepare_cached("SELECT data, saved FROM details WHERE name = ?")?
        .query_row([key], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((data, saved)) = saved else {
        return Ok(None);
    };
    let details: Details = serde_json::from_str(&data)?;
    let keep_for = match details.imdb_id {
        Some(_) => KEEP_FOR,
        None => KEEP_NOTHING_FOR,
    };
    Ok((Utc::now().timestamp() - saved < keep_for).then_some(details))
}

/// What was found can be shown even when it can't be kept.
pub(crate) fn save(key: &str, details: &Details) {
    let save = || -> Result<()> {
        cache::get_details()?.execute(
            "INSERT OR REPLACE INTO details VALUES (?, ?, ?)",
            params![key, serde_json::to_string(details)?, Utc::now().timestamp()],
        )?;
        Ok(())
    };
    if let Err(e) = save() {
        log::log(format!("Failed to keep the details: {e:#}"));
    }
}

/// Of the title that the user chose. Nothing from the provider then, as that is about the wrong one.
async fn get_chosen(kind: &str, id: &str) -> Result<Details> {
    let key = format!("chosen:{kind}:{id}");
    if let Some(saved) = load(&key)? {
        return Ok(saved);
    }
    let meta = fetch_title(&get_client(CINEMETA)?, kind, id).await?;
    let details = Details { title: text(&meta, "name").unwrap_or_default(), ..read_database(&meta) };
    save(&key, &details);
    Ok(details)
}

async fn fetch_title(client: &Client, kind: &str, id: &str) -> Result<Value> {
    let url = Url::parse(&format!("{CINEMETA}/meta/{kind}/{id}.json"))?;
    Ok(fetch(client, url).await?["meta"].take())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Title {
    imdb_id: String,
    title: String,
    year: Option<String>,
    poster: Option<String>,
}

/// By name, or by the number that IMDb gives it.
pub async fn search_titles(query: &str, media_type: u8) -> Result<Vec<Title>> {
    let (client, kind) = (get_client(CINEMETA)?, get_kind(media_type)?);
    if let Some(id) = find_imdb_id(query) {
        return Ok(read_title(&fetch_title(&client, kind, id).await?).into_iter().collect());
    }
    // The database finds less with a year next to the title.
    let (title, year) = parse_title(query.trim());
    if title.is_empty() {
        return Ok(Vec::new());
    }
    let results = fetch(&client, get_search_address(kind, &title)?).await?;
    let mut titles: Vec<Title> = results["metas"].as_array().into_iter().flatten().filter_map(read_title).collect();
    if let Some(year) = year {
        let year = year.to_string();
        titles.sort_by_key(|x| x.year.as_deref().is_none_or(|x| !x.starts_with(&year)));
    }
    Ok(titles)
}

/// Also in a link of IMDb.
fn find_imdb_id(text: &str) -> Option<&str> {
    let part = text.split(|c: char| !c.is_ascii_alphanumeric()).find(|x| x.len() >= 9 && x.starts_with("tt"))?;
    part[2..].bytes().all(|x| x.is_ascii_digit()).then_some(part)
}

fn read_title(meta: &Value) -> Option<Title> {
    Some(Title {
        imdb_id: text(meta, "imdb_id")?,
        title: text(meta, "name")?,
        year: text(meta, "releaseInfo").map(|year| year.trim_end_matches(['–', '-']).to_string()),
        poster: text(meta, "poster"),
    })
}

/// Only sends the title.
async fn get_from_database(kind: &str, title: &str, year: Option<i32>) -> Result<Details> {
    let client = get_client(CINEMETA)?;
    let found = search_database(&client, kind, title, year).await?;
    let Some(id) = found.as_ref().and_then(|found| found["imdb_id"].as_str()) else {
        return Ok(Details::default());
    };
    Ok(read_database(&fetch_title(&client, kind, id).await?))
}

pub(crate) fn get_client(address: &str) -> Result<Client> {
    Ok(crate::vpn::client_for(address)?.timeout(TIMEOUT).build()?)
}

/// The file of a picture, for finding out its colours.
pub async fn get_picture(url: &str) -> Result<Vec<u8>> {
    // Errors leave out the address, as the provider's can contain the login.
    let download = async {
        let mut response = get_client(url)?.get(url).send().await?.error_for_status()?;
        let mut picture = Vec::new();
        while let Some(part) = response.chunk().await? {
            picture.extend_from_slice(&part);
            if picture.len() > MAX_PICTURE {
                bail!("picture is too large");
            }
        }
        Ok(picture)
    };
    download.await.map_err(|e: anyhow::Error| match e.downcast::<reqwest::Error>() {
        Ok(e) => e.without_url().into(),
        Err(e) => e,
    })
}

async fn search_database(
    client: &Client,
    kind: &str,
    title: &str,
    year: Option<i32>,
) -> Result<Option<Value>> {
    let results = fetch(client, get_search_address(kind, title)?).await?;
    Ok(pick(&results["metas"], title, year).cloned())
}

fn get_search_address(kind: &str, title: &str) -> Result<Url> {
    let mut url = Url::parse(CINEMETA)?;
    url.path_segments_mut()
        .ok()
        .context("invalid address")?
        .extend(["catalog", kind, "top", &format!("search={title}.json")]);
    Ok(url)
}

async fn fetch(client: &Client, url: Url) -> Result<Value> {
    let response = client.get(url).send().await?.error_for_status()?;
    Ok(response.json().await?)
}

/// Finds the right film among the results. Rather none than a wrong one.
pub(crate) fn pick<'a>(results: &'a Value, title: &str, year: Option<i32>) -> Option<&'a Value> {
    let wanted = simplify(title);
    let score = |result: &Value| {
        let name = simplify(result["name"].as_str()?);
        let released: Option<i32> = result["releaseInfo"].as_str()?.get(..4)?.parse().ok();
        let apart = match (year, released) {
            (Some(year), Some(released)) => (year - released).abs(),
            (Some(_), None) => return None,
            (None, _) => 0,
        };
        let same = name == wanted;
        let similar = name.starts_with(&wanted) || wanted.starts_with(&name);
        match (same, apart) {
            (true, 0) => Some(0),
            (true, 1) => Some(1),
            (false, 0) if similar && year.is_some() => Some(2),
            _ => None,
        }
    };
    results
        .as_array()?
        .iter()
        .filter(|result| result["imdb_id"].is_string())
        .filter_map(|result| Some((score(result)?, result)))
        // The first of the best, as the database puts the best known one first.
        .min_by_key(|(score, _)| *score)
        .map(|(_, result)| result)
}

fn read_database(meta: &Value) -> Details {
    let year = text(meta, "releaseInfo").map(|year| year.trim_end_matches('–').to_string());
    let episodes = meta["videos"].as_array().map(|videos| {
        videos
            .iter()
            .filter_map(|video| {
                Some(EpisodeDetails {
                    season: video["season"].as_i64()?,
                    episode: video["episode"].as_i64().or(video["number"].as_i64())?,
                    title: text(video, "name").or(text(video, "title")),
                    description: text(video, "overview").or(text(video, "description")),
                    image: text(video, "thumbnail"),
                    released: text(video, "released"),
                })
            })
            .collect()
    });
    Details {
        title: String::new(),
        year,
        description: text(meta, "description"),
        rating: text(meta, "imdbRating"),
        rating_from_imdb: true,
        age: None,
        minutes: text(meta, "runtime").and_then(|runtime| read_minutes(&runtime)),
        genres: list(meta, "genres"),
        cast: list(meta, "cast"),
        directors: list(meta, "director"),
        country: text(meta, "country"),
        awards: text(meta, "awards"),
        poster: text(meta, "poster"),
        background: text(meta, "background")
            .map(|image| image.replace("/background/medium/", "/background/big/")),
        logo: text(meta, "logo"),
        trailer: meta["trailers"][0]["source"].as_str().map(str::to_string),
        imdb_id: text(meta, "imdb_id"),
        tmdb: meta["moviedb_id"].as_i64(),
        episodes: episodes.unwrap_or_default(),
    }
}

async fn get_from_provider(channel: &Channel) -> Result<Details> {
    let source = sql::get_source_from_id(channel.source_id.context("no source id")?)?;
    let info = match channel.media_type {
        media_type::MOVIE => xtream::get_movie_info(source, channel).await?,
        _ if source.source_type == source_type::XTREAM => {
            xtream::get_show_info(source, channel).await?
        }
        // Other playlists don't say which of the provider's shows it is.
        _ => return Ok(Details::default()),
    };
    Ok(read_provider(&info))
}

fn read_provider(info: &Value) -> Details {
    let first = |names: &[&str]| names.iter().find_map(|name| text(info, name));
    let minutes = info["duration_secs"]
        .as_i64()
        .map(|seconds| seconds / 60)
        .or_else(|| first(&["duration", "episode_run_time", "runtime"]).and_then(|t| read_minutes(&t)));
    let background = info["backdrop_path"][0]
        .as_str()
        .or(info["backdrop_path"].as_str())
        .filter(|image| image.starts_with("http"))
        .map(str::to_string);
    let rating = first(&["rating"])
        .and_then(|rating| rating.parse::<f32>().ok())
        .filter(|rating| *rating > 0.0)
        .map(|rating| format!("{rating:.1}"));
    Details {
        year: first(&["releasedate", "releaseDate", "release_date"])
            .and_then(|date| date.get(..4).map(str::to_string)),
        age: ["mpaa_rating", "mpaa", "age"].iter().find_map(|name| age::read_provided(&text(info, name)?)),
        description: first(&["plot", "description"]),
        rating,
        minutes: minutes.filter(|minutes| *minutes > 0),
        genres: list(info, "genre"),
        cast: list(info, "cast"),
        directors: list(info, "director"),
        country: first(&["country"]),
        background,
        trailer: first(&["youtube_trailer"]),
        ..Default::default()
    }
}

/// Text that has something in it. Numbers are fine too.
fn text(value: &Value, name: &str) -> Option<String> {
    let text = match &value[name] {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (!text.is_empty() && text != "N/A").then_some(text)
}

/// Either a list, or text with commas.
fn list(value: &Value, name: &str) -> Vec<String> {
    let items: Vec<&str> = match &value[name] {
        Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
        Value::String(text) => text.split([',', '/']).collect(),
        _ => Vec::new(),
    };
    items
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty() && item != "N/A")
        .collect()
}

/// Reads "114 min", "1h 54min", "01:54:00" and "114".
fn read_minutes(text: &str) -> Option<i64> {
    let numbers: Vec<i64> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|number| number.parse().ok())
        .collect();
    let has_hours = text.contains(':') || text.contains('h');
    match numbers[..] {
        [hours] if has_hours => Some(hours * 60),
        [minutes] => Some(minutes),
        [hours, minutes, ..] if has_hours => Some(hours * 60 + minutes),
        [minutes, ..] => Some(minutes),
        [] => None,
    }
}

#[cfg(test)]
mod test_details {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_the_right_film() {
        let results = json!([
            {"name": "Body Doubles", "imdb_id": "tt1", "releaseInfo": "2006"},
            {"name": "Body Double", "imdb_id": "tt2", "releaseInfo": "1984"},
            {"name": "Body Double", "imdb_id": "tt3", "releaseInfo": "2010"},
        ]);
        let pick = |title, year| {
            pick(&results, title, year).and_then(|found| text(found, "imdb_id"))
        };
        assert_eq!(pick("Body Double", Some(1984)), Some("tt2".into()));
        assert_eq!(pick("body double", Some(2011)), Some("tt3".into()));
        assert_eq!(pick("Body Double", None), Some("tt2".into()));
        assert_eq!(pick("Body Double", Some(1990)), None);
        assert_eq!(pick("Something else", Some(1984)), None);
    }

    #[test]
    fn prefers_the_year_of_tmdb() {
        let get = |found: &str, known: &str| {
            let of = |x: &str| Details { year: Some(x.into()), ..Default::default() };
            prefer(of(found), of(known)).year.unwrap()
        };
        assert_eq!(get("2018", "2014"), "2018");
        assert_eq!(get("2020", "2020–2026"), "2020–2026");
    }

    #[test]
    fn reads_lengths() {
        assert_eq!(read_minutes("114 min"), Some(114));
        assert_eq!(read_minutes("1h 54min"), Some(114));
        assert_eq!(read_minutes("01:54:00"), Some(114));
        assert_eq!(read_minutes("2h"), Some(120));
        assert_eq!(read_minutes(""), None);
    }

    #[test]
    fn fills_in_what_the_provider_leaves_out() {
        let provider = read_provider(&json!({
            "plot": "From the provider", "cast": "Ann, Bob", "rating": "6.12", "duration_secs": 6840,
            "backdrop_path": [], "genre": "", "director": null
        }));
        let database = read_database(&json!({
            "description": "From IMDb", "imdbRating": "6.8", "cast": ["Cy"], "genres": ["Crime"],
            "director": ["Brian De Palma"], "releaseInfo": "1984", "imdb_id": "tt2",
            "videos": [{"season": 1, "episode": 2, "name": "Two"}]
        }));
        let merged = merge(provider, database);
        assert_eq!(merged.description.as_deref(), Some("From the provider"));
        assert_eq!(merged.cast, ["Ann", "Bob"]);
        assert_eq!(merged.rating.as_deref(), Some("6.8"));
        assert!(merged.rating_from_imdb);
        assert_eq!(merged.minutes, Some(114));
        assert_eq!(merged.genres, ["Crime"]);
        assert_eq!(merged.directors, ["Brian De Palma"]);
        assert_eq!(merged.episodes[0].title.as_deref(), Some("Two"));
    }
}
