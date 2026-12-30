//! Who plays in films and shows, and what else they are in. That comes from TMDB (tmdb.rs), and the app itself looks for those in the playlists.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use crate::{
    cache, details,
    log::log,
    media_type, sql,
    titles::{parse_title, simplify},
    tmdb,
    types::Channel,
};

const MIN_QUERY: usize = 3;
const MAX_QUERY: usize = 60;
const KEEP_FOR: i64 = 30 * 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Actor {
    /// At TMDB. Nothing when only the provider knows them.
    pub id: Option<i64>,
    pub name: String,
    pub character: Option<String>,
    pub photo: Option<String>,
}

pub async fn get(channel: Channel) -> Result<Vec<Actor>> {
    let details = details::get_details(channel).await?;
    if !details.actors.is_empty() {
        return Ok(details.actors);
    }
    Ok(details.cast.into_iter().map(|name| Actor { id: None, name, character: None, photo: None }).collect())
}

/// For the page about an actor. Dates are written like 1940-04-25.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub description: Option<String>,
    pub photo: Option<String>,
    pub born: Option<String>,
    pub died: Option<String>,
    pub birthplace: Option<String>,
}

pub async fn get_person(name: &str, id: Option<i64>) -> Result<Option<Person>> {
    let Some(id) = find_id(name, id).await? else { return Ok(None) };
    let key = format!("about person:{id}");
    if let Some(known) = cache::recall(&key, |_| KEEP_FOR)? {
        return Ok(Some(known));
    }
    let person = tmdb::get_person(id).await?;
    cache::remember(&key, &person)?;
    Ok(Some(person))
}

/// The provider only gives names.
async fn find_id(name: &str, id: Option<i64>) -> Result<Option<i64>> {
    if id.is_some() {
        return Ok(id);
    }
    Ok(find_people(&simplify(name)).await?.into_iter().find(|x| simplify(&x.name) == simplify(name)).and_then(|x| x.id))
}

/// Something that an actor is in, or that is popular.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub title: String,
    pub year: Option<i32>,
    pub series: bool,
}

/// The other films and shows in the playlists that this actor is in. The newest comes first.
/// Without a channel, all of them.
pub async fn get_others(channel: Option<Channel>, name: &str, id: Option<i64>) -> Result<Vec<Channel>> {
    let Some(id) = find_id(name, id).await? else { return Ok(Vec::new()) };
    let credits = get_credits(id).await?;
    let find = move || find_in_playlists(&credits, channel.as_ref(), &read_names(sql::get_film_names()?));
    tokio::task::spawn_blocking(find).await?
}

async fn get_credits(id: i64) -> Result<Vec<Credit>> {
    let key = format!("credits of:{id}");
    if let Some(known) = cache::recall(&key, |_| KEEP_FOR)? {
        return Ok(known);
    }
    let credits = tmdb::get_credits(id).await?;
    cache::remember(&key, &credits)?;
    Ok(credits)
}

async fn find_people(query: &str) -> Result<Vec<Actor>> {
    let key = format!("actors:{query}");
    if let Some(known) = cache::recall(&key, |_| KEEP_FOR)? {
        return Ok(known);
    }
    let people = tmdb::find_people(query).await?;
    cache::remember(&key, &people)?;
    Ok(people)
}

/// Someone from a search, with what they are in.
#[derive(Debug, Serialize)]
pub struct FoundActor {
    #[serde(flatten)]
    actor: Actor,
    /// Never empty. The newest comes first.
    channels: Vec<Channel>,
}

/// The actors with this name that are in something from the playlists.
pub async fn search(query: &str) -> Result<Vec<FoundActor>> {
    let query = simplify(query);
    if !(MIN_QUERY..=MAX_QUERY).contains(&query.chars().count()) {
        return Ok(Vec::new());
    }
    let mut asking = JoinSet::new();
    for actor in find_people(&query).await? {
        let Some(id) = actor.id else { continue };
        asking.spawn(async move { (get_credits(id).await, actor) });
    }
    let mut people = Vec::new();
    while let Some(answer) = asking.join_next().await {
        match answer? {
            (Ok(credits), actor) => people.push((actor, credits)),
            (Err(e), _) => log(format!("An actor couldn't be looked up: {e:#}")),
        }
    }
    if people.is_empty() {
        return Ok(Vec::new());
    }
    tokio::task::spawn_blocking(move || {
        let listed = read_names(sql::get_film_names()?);
        let mut found = Vec::new();
        for (actor, credits) in people {
            let channels = find_in_playlists(&credits, None, &listed)?;
            if !channels.is_empty() {
                found.push(FoundActor { actor, channels });
            }
        }
        found.sort_by_key(|x| (simplify(&x.actor.name) != query, std::cmp::Reverse(x.channels.len())));
        Ok(found)
    })
    .await?
}

fn find_in_playlists(credits: &[Credit], but: Option<&Channel>, listed: &[Listed]) -> Result<Vec<Channel>> {
    let mut found = pick(credits, but, listed);
    found.sort_by_key(|x| std::cmp::Reverse(x.year));
    let ids: Vec<i64> = found.into_iter().map(|x| x.id).collect();
    get_in_order(&ids)
}

pub fn get_in_order(ids: &[i64]) -> Result<Vec<Channel>> {
    let mut channels = sql::get_channels_by_ids(ids)?;
    channels.sort_by_key(|x| ids.iter().position(|id| x.id == Some(*id)));
    Ok(channels)
}

/// A film or show from the playlists, ready to compare.
pub struct Listed {
    id: i64,
    /// Whether it's a show, and the simplified title.
    key: (bool, String),
    year: Option<i32>,
}

/// Takes a moment, as there can be tens of thousands.
pub fn read_names(names: Vec<(i64, String, u8)>) -> Vec<Listed> {
    let read = |(id, name, kind): (i64, String, u8)| {
        let (title, year) = parse_title(&name);
        Listed { id, key: (kind == media_type::SERIE, simplify(&title)), year }
    };
    names.into_iter().map(read).collect()
}

/// Something that is in the playlists.
#[derive(Debug, PartialEq)]
pub struct Picked {
    /// Among the ones that were looked for.
    pub place: usize,
    pub year: Option<i32>,
    pub id: i64,
}

/// Each film once, although playlists often have it in more categories.
pub fn pick(credits: &[Credit], but: Option<&Channel>, listed: &[Listed]) -> Vec<Picked> {
    let mut wanted: HashMap<(bool, String), Vec<(usize, Option<i32>)>> = HashMap::new();
    for (place, credit) in credits.iter().enumerate() {
        wanted.entry((credit.series, simplify(&credit.title))).or_default().push((place, credit.year));
    }
    let own = but.map(|x| (x.media_type == media_type::SERIE, simplify(&parse_title(&x.name).0)));
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for Listed { id, key, year } in listed {
        if own.as_ref() == Some(key) {
            continue;
        }
        let Some(years) = wanted.get(key) else { continue };
        let same = years.iter().find(|x| match (year, x.1) {
            (Some(year), Some(credit)) => (year - credit).abs() <= 1,
            // Without a year it's probably the right one, but not when only the playlist has one.
            (None, _) => true,
            (Some(_), None) => false,
        });
        if let Some((place, credit)) = same
            && seen.insert((key, *credit))
        {
            found.push(Picked { place: *place, year: year.or(*credit), id: *id });
        }
    }
    found
}

#[cfg(test)]
mod test_cast {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_right_films() {
        let credit = |title: &str, year, series| Credit { title: title.into(), year: Some(year), series };
        let credits = [credit("Heat", 1995, false), credit("The Godfather Part II", 1974, false), credit("Hunters", 2020, true)];
        let heat: Channel =
            serde_json::from_value(json!({"name": "Heat - 1995", "media_type": 1, "favorite": false})).unwrap();
        let listed = |id, name: &str, kind| (id, name.to_string(), kind);
        let found = pick(&credits, Some(&heat), &read_names(vec![
            listed(1, "Heat - 1995", 1),
            listed(2, "The Godfather Part II (1974)", 1),
            listed(3, "The Godfather: Part II - 1974", 1),
            listed(4, "Hunters", 2),
            listed(5, "Hunters", 1),
            listed(6, "Hunters (1999)", 2),
            listed(7, "Other - 2000", 1),
        ]));
        let expected = [Picked { place: 1, year: Some(1974), id: 2 }, Picked { place: 2, year: Some(2020), id: 4 }];
        assert_eq!(found, expected);
    }
}
