//! Photos of actors and who they play, from TVmaze (tvmaze.com), a free database of TV shows. That only gets the IMDb number
//! of a show, or the names of a film's actors. What else an actor is in comes from there too, and from Cinemeta, which only
//! gets the actor's name. The app itself looks for those in the playlists.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use anyhow::{Result, anyhow};
use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinSet;

use crate::{
    cache, details,
    log::log,
    media_type, sql,
    titles::{parse_title, simplify},
    types::Channel,
};

const DATABASE: &str = "https://api.tvmaze.com";
/// It asks programs to say what they are.
pub const DESCRIPTION: &str = "IPTV-player/1.0 (desktop app)";
const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_ACTORS: usize = 16;
/// TVmaze allows 20 questions in 10 seconds.
const MAX_LOOKUPS: usize = 12;
/// Each one takes another question to TVmaze.
const MAX_FOUND: usize = 6;
const MIN_QUERY: usize = 3;
const MAX_QUERY: usize = 60;
const DAY: i64 = 24 * 60 * 60;
const KEEP_FOR: i64 = 60 * DAY;
/// A photo may be added.
const KEEP_NOTHING_FOR: i64 = 7 * DAY;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Actor {
    /// At TVmaze.
    id: Option<i64>,
    name: String,
    character: Option<String>,
    photo: Option<String>,
}

pub async fn get(channel: Channel) -> Result<Vec<Actor>> {
    let details = details::get_details(channel.clone()).await?;
    let client = get_client(TIMEOUT)?;
    if channel.media_type == media_type::SERIE
        && let Some(id) = &details.imdb_id
    {
        match get_from_show(&client, id).await {
            Ok(actors) if !actors.is_empty() => return Ok(actors),
            Ok(_) => {}
            Err(e) => log(format!("No cast from the show: {e:#}")),
        }
    }
    let mut actors = Vec::new();
    // Once TVmaze says it's too much, or there is no internet, the rest gets no photo this time.
    let mut working = true;
    for name in details.cast.into_iter().take(MAX_LOOKUPS) {
        let found = match find_person(&client, &name, working).await {
            Ok(found) => found,
            Err(e) => {
                log(format!("No photo of an actor: {e:#}"));
                working = false;
                None
            }
        };
        let (id, photo) = found.map_or((None, None), |x| (Some(x.id), x.photo));
        actors.push(Actor { id, name, character: None, photo });
    }
    Ok(actors)
}

fn get_client(timeout: Duration) -> Result<Client> {
    Ok(crate::vpn::client_for(DATABASE)?.user_agent(DESCRIPTION).timeout(timeout).build()?)
}

async fn get_from_show(client: &Client, id: &str) -> Result<Vec<Actor>> {
    let key = format!("cast:{id}");
    if let Some(known) = cache::recall::<Vec<Actor>>(&key, |x| if x.is_empty() { KEEP_NOTHING_FOR } else { KEEP_FOR })? {
        return Ok(known);
    }
    let show = fetch(client, "/lookup/shows", &[("imdb", id)]).await?;
    let actors = match show["id"].as_i64() {
        Some(number) => read_cast(&fetch(client, &format!("/shows/{number}/cast"), &[]).await?),
        None => Vec::new(),
    };
    cache::remember(&key, &actors)?;
    Ok(actors)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Person {
    id: i64,
    photo: Option<String>,
}

async fn find_person(client: &Client, name: &str, ask: bool) -> Result<Option<Person>> {
    let key = format!("person:{}", simplify(name));
    let keep_for = |x: &Option<Person>| if x.is_none() { KEEP_NOTHING_FOR } else { KEEP_FOR };
    if let Some(known) = cache::recall::<Option<Person>>(&key, keep_for)? {
        return Ok(known);
    }
    if !ask {
        return Ok(None);
    }
    let person = read_person(&fetch(client, "/search/people", &[("q", name)]).await?, name);
    cache::remember(&key, &person)?;
    Ok(person)
}

/// Nothing when TVmaze doesn't know it.
async fn fetch(client: &Client, path: &str, query: &[(&str, &str)]) -> Result<Value> {
    let url = Url::parse_with_params(&format!("{DATABASE}{path}"), query)?;
    let response = client.get(url).send().await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(Value::Null);
    }
    Ok(response.error_for_status()?.json().await?)
}

fn read_photo(person: &Value) -> Option<String> {
    person["image"]["medium"].as_str().map(str::to_string)
}

fn read_cast(cast: &Value) -> Vec<Actor> {
    let mut actors: Vec<Actor> = Vec::new();
    for item in cast.as_array().into_iter().flatten() {
        let Some(name) = item["person"]["name"].as_str() else { continue };
        // Some play more than one.
        if actors.len() == MAX_ACTORS || actors.iter().any(|x| x.name == name) {
            continue;
        }
        let character = item["character"]["name"].as_str().map(str::to_string);
        let id = item["person"]["id"].as_i64();
        actors.push(Actor { id, name: name.to_string(), character, photo: read_photo(&item["person"]) });
    }
    actors
}

/// Only someone with exactly this name, as it would otherwise be somebody else. Rather one with a photo.
fn read_person(results: &Value, name: &str) -> Option<Person> {
    let wanted = simplify(name);
    let people = results.as_array()?.iter().map(|x| &x["person"]);
    people
        .filter(|x| x["name"].as_str().is_some_and(|x| simplify(x) == wanted))
        .filter_map(|x| Some(Person { id: x["id"].as_i64()?, photo: read_photo(x) }))
        .min_by_key(|x| x.photo.is_none())
}

/// Something that an actor is in, or that is popular.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub title: String,
    pub year: Option<i32>,
    pub series: bool,
    /// Artwork without a title in it, about 500 pixels wide.
    #[serde(default)]
    pub wide: Option<String>,
    /// The title as a picture.
    #[serde(default)]
    pub logo: Option<String>,
    /// TMDB's number of it.
    #[serde(default)]
    pub tmdb: Option<i64>,
    /// The main one, such as "Drama".
    #[serde(default)]
    pub genre: Option<String>,
}

/// The other films and shows in the playlists that this actor is in. The newest comes first.
/// Without a channel, all of them.
pub async fn get_others(channel: Option<Channel>, name: &str, id: Option<i64>) -> Result<Vec<Channel>> {
    let credits = get_credits(name, id).await?;
    let find = move || {
        let credits = [credits.known_for, credits.shows].concat();
        find_in_playlists(&credits, channel.as_ref(), &read_names(sql::get_film_names()?))
    };
    tokio::task::spawn_blocking(find).await?
}

struct Credits {
    /// By name, from Cinemeta: films and shows.
    known_for: Vec<Credit>,
    /// From TVmaze.
    shows: Vec<Credit>,
}

async fn get_credits(name: &str, id: Option<i64>) -> Result<Credits> {
    match tokio::join!(get_films(name), get_shows(id)) {
        (Err(e), Err(_)) => Err(e),
        (films, shows) => {
            for e in [films.as_ref().err(), shows.as_ref().err()].into_iter().flatten() {
                log(format!("Not everything of an actor: {e:#}"));
            }
            Ok(Credits { known_for: films.unwrap_or_default(), shows: shows.unwrap_or_default() })
        }
    }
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
        asking.spawn(async move { (get_credits(&actor.name, actor.id).await, actor) });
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
        for (actor, Credits { known_for, shows }) in people {
            // Cinemeta also finds titles. A name of one word, such as "Friends", is only an actor when TVmaze says so.
            if !actor.name.trim().contains(' ') && pick(&shows, None, &listed).is_empty() {
                continue;
            }
            let channels = find_in_playlists(&[known_for, shows].concat(), None, &listed)?;
            if !channels.is_empty() {
                found.push(FoundActor { actor, channels });
            }
        }
        found.sort_by_key(|x| (simplify(&x.actor.name) != query, std::cmp::Reverse(x.channels.len())));
        Ok(found)
    })
    .await?
}

async fn find_people(query: &str) -> Result<Vec<Actor>> {
    let key = format!("people:{query}");
    if let Some(known) = cache::recall(&key, |x: &Vec<Actor>| if x.is_empty() { KEEP_NOTHING_FOR } else { KEEP_FOR })? {
        return Ok(known);
    }
    let people = read_people(&fetch(&get_client(TIMEOUT)?, "/search/people", &[("q", query)]).await?, query);
    cache::remember(&key, &people)?;
    Ok(people)
}

/// TVmaze also gives names that only look like it. The ones with a photo are the best known.
fn read_people(results: &Value, query: &str) -> Vec<Actor> {
    let mut people: Vec<(String, Actor)> = Vec::new();
    for person in results.as_array().into_iter().flatten().map(|x| &x["person"]) {
        let Some(name) = person["name"].as_str() else { continue };
        let simple = simplify(name);
        if query.split(' ').all(|x| simple.split(' ').any(|word| word == x)) {
            let actor = Actor {
                id: person["id"].as_i64(),
                name: name.to_string(),
                character: None,
                photo: read_photo(person),
            };
            people.push((simple, actor));
        }
    }
    people.sort_by_key(|(_, x)| x.photo.is_none());
    let mut seen = HashSet::new();
    people.retain(|(name, _)| seen.insert(name.clone()));
    people.into_iter().map(|(_, x)| x).take(MAX_FOUND).collect()
}

async fn get_shows(id: Option<i64>) -> Result<Vec<Credit>> {
    let Some(id) = id else { return Ok(Vec::new()) };
    let key = format!("shows of:{id}");
    if let Some(known) = cache::recall(&key, |_| KEEP_FOR)? {
        return Ok(known);
    }
    let answer = fetch(&get_client(TIMEOUT)?, &format!("/people/{id}/castcredits"), &[("embed", "show")]).await?;
    let read = |x: &Value| {
        let show = &x["_embedded"]["show"];
        let year = show["premiered"].as_str().and_then(|x| x.get(..4)?.parse().ok());
        Some(Credit { title: show["name"].as_str()?.to_string(), year, series: true, wide: None, logo: None, tmdb: None, genre: None })
    };
    let credits: Vec<Credit> = answer.as_array().into_iter().flatten().filter_map(read).collect();
    cache::remember(&key, &credits)?;
    Ok(credits)
}

/// The best known ones, at most 20 films and 20 shows.
async fn get_films(name: &str) -> Result<Vec<Credit>> {
    let key = format!("films of:{}", simplify(name));
    if let Some(known) = cache::recall(&key, |_: &Vec<Credit>| KEEP_FOR)? {
        return Ok(known);
    }
    let client = get_client(TIMEOUT)?;
    let search = async |kind: &str| -> Result<Value> {
        let mut url = Url::parse(details::CINEMETA)?;
        let parts = ["catalog", kind, "top", &format!("search={name}.json")];
        url.path_segments_mut().map_err(|()| anyhow!("Not an address"))?.pop_if_empty().extend(parts);
        Ok(client.get(url).send().await?.error_for_status()?.json().await?)
    };
    let (films, shows) = tokio::try_join!(search("movie"), search("series"))?;
    let credits = [read_films(&films, name, false), read_films(&shows, name, true)].concat();
    cache::remember(&key, &credits)?;
    Ok(credits)
}

/// Leaves out what is only about somebody, such as "Matthew Perry: A Hollywood Tragedy".
fn read_films(answer: &Value, name: &str, series: bool) -> Vec<Credit> {
    let name = simplify(name);
    read_titles(answer, series).into_iter().filter(|x| !simplify(&x.title).contains(&name)).collect()
}

/// From a list of Cinemeta.
pub fn read_titles(answer: &Value, series: bool) -> Vec<Credit> {
    let read = |x: &Value| {
        // Such as "2019–2027"
        let year = x["releaseInfo"].as_str().and_then(|x| x.get(..4)?.parse().ok());
        let text = |x: &Value| x.as_str().map(str::to_string);
        Some(Credit { title: x["name"].as_str()?.to_string(), year, series, wide: text(&x["background"]), logo: text(&x["logo"]), tmdb: x["moviedb_id"].as_i64(), genre: text(&x["genres"][0]) })
    };
    answer["metas"].as_array().into_iter().flatten().filter_map(read).collect()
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
    fn reads_a_cast() {
        let person = |name: &str| json!({"name": name, "image": {"medium": format!("http://x/{name}.jpg")}});
        let cast = json!([
            {"person": person("Ann"), "character": {"name": "Bea"}},
            {"person": person("Ann"), "character": {"name": "Twin of Bea"}},
            {"person": {"name": "Cat", "image": null}, "character": {"name": "Dee"}},
        ]);
        let actors = read_cast(&cast);
        assert_eq!(actors.len(), 2);
        assert_eq!(actors[0].character.as_deref(), Some("Bea"));
        assert_eq!(actors[0].photo.as_deref(), Some("http://x/Ann.jpg"));
        assert_eq!(actors[1].photo, None);
        assert!(read_cast(&Value::Null).is_empty());
    }

    #[test]
    fn only_takes_the_right_person() {
        let results = json!([
            {"person": {"id": 1, "name": "Val Wilmer", "image": {"medium": "wrong"}}},
            {"person": {"id": 2, "name": "Val Kilmer", "image": null}},
            {"person": {"id": 3, "name": "Val Kilmer", "image": {"medium": "right"}}},
        ]);
        assert_eq!(read_person(&results, "Val Kilmer"), Some(Person { id: 3, photo: Some("right".into()) }));
        assert_eq!(read_person(&results, "Val Kil"), None);
    }

    #[test]
    fn searches_people_by_whole_words() {
        let person = |id: i64, name: &str, photo: Option<&str>| json!({"person": {"id": id, "name": name, "image": photo.map(|x| json!({"medium": x}))}});
        let results = json!([
            person(1, "Drew Hanks", None),
            person(2, "Tom Hanks", None),
            person(3, "Tom Hanks", Some("right")),
            person(4, "Tim Hankson", Some("other")),
        ]);
        let ids = |query: &str| read_people(&results, query).iter().map(|x| x.id.unwrap()).collect::<Vec<_>>();
        assert_eq!(ids("hanks"), [3, 1]);
        assert_eq!(ids("tom hanks"), [3]);
        assert!(ids("tom han").is_empty());
        assert!(read_people(&Value::Null, "tom").is_empty());
    }

    #[test]
    fn finds_the_right_films() {
        let film = |name: &str, year: &str| json!({"name": name, "releaseInfo": year});
        let films = json!({"metas": [
            film("Al Pacino: The Reluctant Star", "2020"),
            film("Heat", "1995"),
            film("The Godfather Part II", "1974"),
        ]});
        let mut credits = read_films(&films, "Al Pacino", false);
        assert_eq!(credits.len(), 2);
        credits.extend(read_films(&json!({"metas": [film("Hunters", "2020–2023")]}), "Al Pacino", true));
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
