//! What was added last, and the recent films and shows that are popular now, as far as they are in the playlists. The list is what many people look at
//! on TMDB this week. It's the same for everybody, so nothing is sent there.

use std::collections::HashSet;

use anyhow::Result;
use chrono::{Datelike, Utc};
use tokio::task::JoinSet;

use crate::{
    cache,
    cast::{self, Credit},
    details,
    log::log,
    media_type, sql,
    titles::{parse_title, simplify},
    tmdb,
    types::Channel,
};

/// Films from this year and the last one, and shows that weren't over before that.
const RECENT_YEARS: i32 = 1;
const MAX_SHOWN: usize = 40;
/// Shows to look up, as some of them were over long ago.
const MAX_ASKED: usize = 60;
/// More than are shown, as the same film is often there in several qualities.
const MAX_ADDED: usize = 300;
const KEEP_FOR: i64 = 6 * 60 * 60;

/// The most popular one first.
pub async fn get(media_type: u8) -> Result<Vec<Channel>> {
    let series = media_type == media_type::SERIE;
    let titles = get_titles(series).await?;
    let mut channels = tokio::task::spawn_blocking(move || find(&titles)).await??;
    if series {
        channels = leave_out_ended(channels).await;
    }
    channels.truncate(MAX_SHOWN);
    Ok(channels)
}

/// Shows that were over before. Their covers need the same details, so nothing is asked twice.
async fn leave_out_ended(channels: Vec<Channel>) -> Vec<Channel> {
    let since = get_first_year();
    let mut asking = JoinSet::new();
    for (place, channel) in channels.into_iter().take(MAX_ASKED).enumerate() {
        asking.spawn(async move {
            let ended = details::get_from_tmdb(&channel).await.ok().flatten().and_then(|x| x.ended);
            (place, ended.is_none_or(|x| x >= since), channel)
        });
    }
    let mut channels = asking.join_all().await;
    channels.sort_by_key(|x| x.0);
    channels.into_iter().filter(|x| x.1).map(|x| x.2).collect()
}

fn get_first_year() -> i32 {
    Utc::now().year() - RECENT_YEARS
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
    let key = format!("popular on TMDB:{kind}");
    if let Some(known) = cache::recall(&key, |_: &Vec<Credit>| KEEP_FOR)? {
        return Ok(known);
    }
    match tmdb::get_popular(series).await {
        Ok(mut titles) => {
            if !series {
                titles.retain(|x| x.year.is_some_and(|x| x >= get_first_year()));
            }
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

fn find(titles: &[Credit]) -> Result<Vec<Channel>> {
    let mut found = cast::pick(titles, None, &cast::read_names(sql::get_film_names()?));
    found.sort_by_key(|x| x.place);
    cast::get_in_order(&found.iter().map(|x| x.id).collect::<Vec<_>>())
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
}
