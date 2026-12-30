//! What was added last, and the recent films and shows that are popular now, as far as they are in the playlists. The list comes from Cinemeta, which
//! is based on IMDb. It's the same for everybody, so nothing is sent there.

use std::{collections::HashSet, time::Duration};

use anyhow::Result;
use chrono::{Datelike, Utc};
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;

use crate::{
    cache,
    cast::{self, Credit},
    details,
    log::log,
    media_type, sql,
    titles::{parse_title, simplify},
    types::Channel,
};

const TIMEOUT: Duration = Duration::from_secs(12);
/// Cinemeta gives 50 at a time. More than are shown, as old ones and what isn't in the playlists are left out.
const PAGES: [&str; 4] = ["top.json", "top/skip=50.json", "top/skip=100.json", "top/skip=150.json"];
/// Films from this year and the last one, and shows that weren't over before that.
const RECENT_YEARS: i32 = 1;
const MAX_SHOWN: usize = 40;
/// So they fit on one line.
const MAX_GENRES: usize = 2;
/// More than are shown, as the same film is often there in several qualities.
const MAX_ADDED: usize = 300;
const KEEP_FOR: i64 = 6 * 60 * 60;

/// With wide artwork, if there is any, and a few words about it.
#[derive(Serialize)]
pub struct Popular {
    #[serde(flatten)]
    channel: Channel,
    wide: Option<String>,
    about: String,
}

/// The most popular one first.
pub async fn get(media_type: u8) -> Result<Vec<Popular>> {
    let series = media_type == media_type::SERIE;
    let titles = get_titles(series).await?;
    tokio::task::spawn_blocking(move || find(&titles)).await?
}

/// What the provider added last, the newest first and each title once.
pub fn get_added(media_type: u8) -> Result<Vec<Channel>> {
    Ok(keep_first(sql::get_last_added(media_type, MAX_ADDED)?))
}

/// How many the provider added since then, each title once.
pub fn count_added_movies(since: i64) -> Result<usize> {
    let names = sql::get_names_added(media_type::MOVIE, since)?;
    Ok(names.iter().map(|x| parse_title(x)).collect::<HashSet<_>>().len())
}

fn keep_first(channels: Vec<Channel>) -> Vec<Channel> {
    let mut seen = HashSet::new();
    let mut channels = channels;
    channels.retain(|x| {
        let (title, year) = parse_title(&x.name);
        let title = simplify(&title);
        // Names in another script may leave nothing.
        title.is_empty() || seen.insert((title, year))
    });
    channels.truncate(MAX_SHOWN);
    channels
}

async fn get_titles(series: bool) -> Result<Vec<Credit>> {
    let kind = if series { "series" } else { "movie" };
    let key = format!("popular, with genres:{kind}");
    if let Some(known) = cache::recall(&key, |_: &Vec<Credit>| KEEP_FOR)? {
        return Ok(known);
    }
    match fetch(kind, series).await {
        Ok(titles) => {
            cache::remember(&key, &titles)?;
            Ok(titles)
        }
        // An older list is better than none.
        Err(e) => match cache::recall(&key, |_: &Vec<Credit>| i64::MAX)? {
            Some(known) => {
                log(format!("No new list of what is popular: {e:#}"));
                Ok(known)
            }
            None => Err(e),
        },
    }
}

async fn fetch(kind: &str, series: bool) -> Result<Vec<Credit>> {
    let client = crate::vpn::client()?.timeout(TIMEOUT).build()?;
    let [a, b, c, d] = PAGES.map(|page| fetch_page(&client, format!("{}/catalog/{kind}/{page}", details::CINEMETA)));
    let (a, b, c, d) = tokio::try_join!(a, b, c, d)?;
    let since = Utc::now().year() - RECENT_YEARS;
    Ok([a, b, c, d].into_iter().flat_map(|page| cast::read_titles(&keep_recent(page, since), series)).collect())
}

fn keep_recent(mut page: Value, since: i32) -> Value {
    if let Some(titles) = page["metas"].as_array_mut() {
        titles.retain(|x| is_recent(x["releaseInfo"].as_str().unwrap_or_default(), since));
    }
    page
}

/// Of a film "2026", of a show "2008–2013", or "2022–" when there is more to come.
fn is_recent(years: &str, since: i32) -> bool {
    let last = years.rsplit(['–', '-']).next().unwrap_or_default().trim();
    (last.is_empty() && !years.is_empty()) || last.parse().is_ok_and(|x: i32| x >= since)
}

async fn fetch_page(client: &Client, url: String) -> Result<Value> {
    Ok(client.get(url).send().await?.error_for_status()?.json().await?)
}

fn find(titles: &[Credit]) -> Result<Vec<Popular>> {
    let mut found = cast::pick(titles, None, &cast::read_names(sql::get_film_names()?));
    found.sort_by_key(|x| x.place);
    found.truncate(MAX_SHOWN);
    let ids: Vec<i64> = found.iter().map(|x| x.id).collect();
    let complete = |channel: Channel| {
        let title = &titles[found.iter().find(|x| channel.id == Some(x.id))?.place];
        Some(Popular { channel, wide: title.wide.clone(), about: describe(title) })
    };
    Ok(cast::get_in_order(&ids)?.into_iter().filter_map(complete).collect())
}

/// Such as "2026 · Drama, Romance".
fn describe(title: &Credit) -> String {
    let genres = title.genres.iter().take(MAX_GENRES).cloned().collect::<Vec<_>>().join(", ");
    title.year.map(|x| x.to_string()).into_iter().chain((!genres.is_empty()).then_some(genres)).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod test_popular {
    use super::*;
    use serde_json::json;

    #[test]
    fn shows_each_title_once() {
        let channel = |name: &str| -> Channel {
            serde_json::from_value(json!({"name": name, "media_type": 1, "favorite": false})).unwrap()
        };
        let names = ["Heat - 1995", "Heat - 2026", "Дом", "Мир", "Alien - 1979", "heat - 1995"];
        let kept: Vec<String> = keep_first(names.map(channel).to_vec()).into_iter().map(|x| x.name).collect();
        assert_eq!(kept, ["Heat - 1995", "Heat - 2026", "Дом", "Мир", "Alien - 1979"]);
    }

    #[test]
    fn only_keeps_recent_ones() {
        let page = json!({"metas": [
            {"name": "Die Hard", "releaseInfo": "1988"},
            {"name": "New", "releaseInfo": "2026", "background": "https://x/background/medium/tt1/img",
                "genres": ["Drama", "Mystery", "Romance"]},
            {"name": "Last year", "releaseInfo": "2025"},
            {"name": "Over", "releaseInfo": "2008–2013"},
            {"name": "Just over", "releaseInfo": "2017–2026"},
            {"name": "Running", "releaseInfo": "2018–"},
            {"name": "Unknown"},
        ]});
        let titles = cast::read_titles(&keep_recent(page, 2025), true);
        assert_eq!(titles[0].wide.as_deref(), Some("https://x/background/small/tt1/img"));
        assert_eq!(titles[1].wide, None);
        assert_eq!((describe(&titles[0]), describe(&titles[1])), ("2026 · Drama, Mystery".into(), "2025".into()));
        let names: Vec<String> = serde_json::to_value(&titles).unwrap().as_array().unwrap().iter()
            .map(|x| x["title"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["New", "Last year", "Just over", "Running"]);
    }
}
