//! Descriptions, ratings, casts and artwork of films and shows, from TMDB (tmdb.rs) and the provider. The user chooses which of them comes first, and
//! the other fills in what is missing.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    age::{self, Age},
    cache,
    cast::Actor,
    edits, log, media_type, source_type, sql,
    titles::parse_title,
    tmdb::{self, Found},
    types::Channel,
    xtream,
};

const TIMEOUT: Duration = Duration::from_secs(12);
/// Some networks never answer for a website they block. The provider's information shouldn't wait for that.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PICTURE: usize = 20 * 1024 * 1024;
const KEEP_FOR: i64 = 30 * 24 * 60 * 60;
/// New films may still be added, and get their artwork later.
const KEEP_INCOMPLETE_FOR: i64 = 2 * 24 * 60 * 60;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub title: String,
    /// Such as "2026", or "2008–2013" of a show that is over.
    pub year: Option<String>,
    pub ended: Option<i32>,
    pub description: Option<String>,
    pub rating: Option<String>,
    pub age: Option<Age>,
    pub minutes: Option<i64>,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    /// The same people with their photos and roles, if TMDB knows them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actors: Vec<Actor>,
    pub directors: Vec<String>,
    pub country: Option<String>,
    /// Only for shows is this needed: playlists have pictures of episodes instead.
    pub poster: Option<String>,
    pub background: Option<String>,
    /// The title is part of the background.
    pub titled: bool,
    /// The title as a picture with a transparent background.
    pub logo: Option<String>,
    /// Id of a YouTube video.
    pub trailer: Option<String>,
    /// Trailers first, and then what else there is to see of it.
    pub videos: Vec<Video>,
    pub imdb_id: Option<String>,
    /// TMDB's number of it.
    pub tmdb: Option<i64>,
    pub episodes: Vec<EpisodeDetails>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video {
    /// Of YouTube.
    pub id: String,
    pub name: String,
    /// Such as "Trailer" or "Behind the scenes".
    pub kind: String,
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

fn is_series(channel: &Channel) -> Result<bool> {
    match channel.media_type {
        media_type::MOVIE => Ok(false),
        media_type::SERIE => Ok(true),
        _ => bail!("Only films and shows have details"),
    }
}

/// The same for every copy of it in the playlists, unless the user chose another title.
fn get_key(what: &str, channel: &Channel) -> String {
    let chosen = edits::get_imdb_id(channel);
    format!("{what}:{}:{}", channel.media_type, chosen.as_ref().unwrap_or(&channel.name))
}

/// Which one of TMDB it is, with what a cover needs. Takes a single small request.
async fn find(channel: &Channel) -> Result<Option<Found>> {
    let series = is_series(channel)?;
    let key = get_key("found", channel);
    if let Some(known) = cache::recall(&key, |x: &Option<Found>| if x.is_some() { KEEP_FOR } else { KEEP_INCOMPLETE_FOR })? {
        return Ok(known);
    }
    let found = match edits::get_imdb_id(channel) {
        Some(id) => tmdb::find_by_imdb(series, &id).await?,
        None => {
            let (title, year) = parse_title(&channel.name);
            tmdb::find(series, &title, year).await?
        }
    };
    cache::remember(&key, &found)?;
    Ok(found)
}

pub async fn get_poster(channel: Channel) -> Result<Option<String>> {
    Ok(find(&channel).await?.and_then(|x| x.poster))
}

pub async fn get_rating(channel: Channel) -> Result<Option<String>> {
    Ok(find(&channel).await?.and_then(|x| x.rating))
}

/// Everything but the episodes. Nothing if it isn't there.
pub async fn get_from_tmdb(channel: &Channel) -> Result<Option<Details>> {
    let key = get_key("from tmdb, with videos", channel);
    let keep_for = |x: &Details| if x.titled || x.logo.is_none() || x.background.is_none() { KEEP_INCOMPLETE_FOR } else { KEEP_FOR };
    if let Some(known) = cache::recall(&key, keep_for)? {
        return Ok(Some(known));
    }
    let Some(found) = find(channel).await? else { return Ok(None) };
    let mut details = tmdb::get_details(is_series(channel)?, found.number).await?;
    // The same as on the cover.
    details.rating = found.rating;
    cache::remember(&key, &details)?;
    Ok(Some(details))
}

async fn get_episodes(number: i64) -> Result<Vec<EpisodeDetails>> {
    let key = format!("episodes:{number}");
    if let Some(known) = cache::recall(&key, |_| KEEP_INCOMPLETE_FOR)? {
        return Ok(known);
    }
    let episodes = tmdb::get_episodes(number).await?;
    cache::remember(&key, &episodes)?;
    Ok(episodes)
}

pub async fn get_details(channel: Channel) -> Result<Details> {
    let series = is_series(&channel)?;
    let found = get_from_tmdb(&channel).await.unwrap_or_else(|e| {
        log::log(format!("No details from TMDB: {e:#}"));
        None
    });
    let (title, year) = parse_title(&channel.name);
    let mut details = match found {
        Some(found) if tmdb::is_chosen() => found,
        found => {
            let found = found.unwrap_or_default();
            // The provider's is of the wrong one, if the user chose another title.
            let provided = if edits::get_imdb_id(&channel).is_some() { Details::default() } else { get_provided(&channel).await };
            merge(provided, found)
        }
    };
    if details.title.is_empty() {
        details.title = title;
    }
    details.year = details.year.or(year.map(|year| year.to_string()));
    if let Some(number) = details.tmdb.filter(|_| series) {
        details.episodes = get_episodes(number).await.unwrap_or_else(|e| {
            log::log(format!("No details of the episodes: {e:#}"));
            Vec::new()
        });
    }
    Ok(details)
}

/// Nothing when the provider can't be asked.
async fn get_provided(channel: &Channel) -> Details {
    let key = get_key("from the provider", channel);
    if let Ok(Some(known)) = cache::recall(&key, |_| KEEP_FOR) {
        return known;
    }
    match get_from_provider(channel).await {
        Ok(details) => {
            if let Err(e) = cache::remember(&key, &details) {
                log::log(format!("Failed to keep the details: {e:#}"));
            }
            details
        }
        Err(e) => {
            log::log(format!("No details from the provider: {e:#}"));
            Details::default()
        }
    }
}

/// The provider's first.
fn merge(provided: Details, found: Details) -> Details {
    let either = |a: Vec<String>, b: Vec<String>| if a.is_empty() { b } else { a };
    Details {
        description: provided.description.or(found.description),
        // The same as on the cover.
        rating: found.rating.or(provided.rating),
        // The British one, while providers have the American one.
        age: found.age.or(provided.age),
        // Also says when a show was over.
        year: found.year.or(provided.year),
        minutes: provided.minutes.or(found.minutes),
        genres: either(provided.genres, found.genres),
        // With photos.
        cast: either(found.cast, provided.cast),
        directors: either(provided.directors, found.directors),
        country: provided.country.or(found.country),
        titled: provided.background.is_none() && found.titled,
        background: provided.background.or(found.background),
        trailer: provided.trailer.or(found.trailer),
        ..found
    }
}

/// Wide, for the cards of what is popular and new.
#[derive(Default, Serialize)]
pub struct Artwork {
    picture: Option<String>,
    /// The title is part of the picture.
    titled: bool,
    logo: Option<String>,
    /// Such as "2026 · Drama".
    about: Option<String>,
}

/// Always TMDB's: providers refuse a whole row at once, and don't say which pictures have a title in them.
pub async fn get_artwork(channel: Channel) -> Result<Artwork> {
    let Some(details) = get_from_tmdb(&channel).await? else { return Ok(Artwork::default()) };
    let year = details.year.as_deref().and_then(|x| x.get(..4));
    let about: Vec<&str> = year.into_iter().chain(details.genres.first().map(String::as_str)).collect();
    Ok(Artwork {
        about: Some(about.join(" · ")).filter(|x| !x.is_empty()),
        picture: details.background.map(|x| x.replace("/w1280/", "/w780/")),
        titled: details.titled,
        logo: details.logo,
    })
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
    let series = media_type == media_type::SERIE;
    let read = |(imdb_id, x): (String, Found)| Title { imdb_id, title: x.title, year: x.year.map(|x| x.to_string()), poster: x.poster };
    if let Some(id) = find_imdb_id(query) {
        let found = tmdb::find_by_imdb(series, id).await?;
        return Ok(found.into_iter().map(|x| read((id.to_string(), x))).collect());
    }
    // It finds less with a year next to the title.
    let (title, year) = parse_title(query.trim());
    if title.is_empty() {
        return Ok(Vec::new());
    }
    let mut titles = tmdb::search(series, &title).await?;
    if year.is_some() {
        titles.sort_by_key(|x| x.1.year != year);
    }
    Ok(titles.into_iter().map(read).collect())
}

/// Also in a link of IMDb.
fn find_imdb_id(text: &str) -> Option<&str> {
    let part = text.split(|c: char| !c.is_ascii_alphanumeric()).find(|x| x.len() >= 9 && x.starts_with("tt"))?;
    part[2..].bytes().all(|x| x.is_ascii_digit()).then_some(part)
}

pub(crate) fn get_client(address: &str) -> Result<Client> {
    Ok(crate::vpn::client_for(address)?.connect_timeout(CONNECT_TIMEOUT).timeout(TIMEOUT).build()?)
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
        let found = Details {
            description: Some("From TMDB".into()),
            rating: Some("6.8".into()),
            cast: vec!["Cy".into()],
            genres: vec!["Crime".into()],
            background: Some("titled.jpg".into()),
            titled: true,
            ..Default::default()
        };
        assert_eq!(merge(provider.clone(), Details::default()).cast, ["Ann", "Bob"]);
        let merged = merge(provider, found);
        assert_eq!(merged.description.as_deref(), Some("From the provider"));
        assert_eq!(merged.cast, ["Cy"]);
        assert_eq!(merged.rating.as_deref(), Some("6.8"));
        assert!(merged.titled);
        assert_eq!(merged.minutes, Some(114));
        assert_eq!(merged.genres, ["Crime"]);
    }
}
