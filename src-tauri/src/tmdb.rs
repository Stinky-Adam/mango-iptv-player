//! All information about films, shows and actors comes from TMDB: free, with a key. It only gets what is looked for: a title, a name or a number.

use std::{collections::HashSet, time::Duration};

use anyhow::{Context, Result};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinSet;
use url::Url;

use crate::{
    age::{self, Age},
    cast::{Actor, Credit, Person},
    details::{self, Details, EpisodeDetails, Video},
    settings,
    titles::simplify,
};

const TMDB: &str = "https://api.themoviedb.org/3";
const PICTURES: &str = "https://image.tmdb.org/t/p";
/// From tmdb-key.txt, which isn't in git (build.rs). Without it there's only what the provider knows.
const KEY: Option<&str> = option_env!("TMDB_KEY");
/// British titles and texts. It gives American ones when there are none.
const LANGUAGE: (&str, &str) = ("language", "en-GB");
const MAX_CAST: usize = 20;
/// Of each kind, as some films have dozens of teasers.
const MAX_VIDEOS: usize = 6;
const TRAILER: &str = "Trailer";
/// What TMDB calls each kind of video, and what the page does. In the order of the page.
const VIDEOS: [(&str, &str); 8] = [
    ("Trailer", TRAILER),
    ("Teaser", "Teaser"),
    ("Clip", "Clip"),
    ("Behind the Scenes", "Behind the scenes"),
    ("Featurette", "Extra"),
    ("Bloopers", "Bloopers"),
    ("Recap", "Recap"),
    ("Opening Credits", "Opening credits"),
];
/// Each one takes another question.
const MAX_FOUND: usize = 6;
const MAX_TITLES: usize = 10;
/// Of 20 titles each. More than are shown, as many aren't in the playlists.
const POPULAR_PAGES: usize = 10;
/// How many seasons fit in one question.
const SEASONS_AT_ONCE: i64 = 20;
/// News and talk shows, where people are themselves.
const AS_THEMSELVES: [i64; 2] = [10763, 10767];

/// Unless the user wants the provider's first.
pub fn is_chosen() -> bool {
    settings::get_settings().is_ok_and(|x| x.metadata_source.as_deref() != Some("provider"))
}

/// Of a list, without everything about it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Found {
    pub number: i64,
    pub title: String,
    pub year: Option<i32>,
    pub rating: Option<String>,
    pub poster: Option<String>,
}

fn get_kind(series: bool) -> &'static str {
    if series { "tv" } else { "movie" }
}

pub async fn find(series: bool, title: &str, year: Option<i32>) -> Result<Option<Found>> {
    let path = format!("search/{}", get_kind(series));
    let results = fetch(&path, &[("query", title), LANGUAGE]).await?;
    if let Some(found) = pick(&results, title, year) {
        return Ok(Some(found));
    }
    // Old ones can be behind many others with the same name, and some only have their American title in the playlist.
    let Some(year) = year else { return Ok(None) };
    let parameter = if series { "first_air_date_year" } else { "primary_release_year" };
    let results = fetch(&path, &[("query", title), (parameter, &year.to_string()), ("language", "en-US")]).await?;
    Ok(pick(&results, title, Some(year)))
}

/// By the number that IMDb gives it.
pub async fn find_by_imdb(series: bool, id: &str) -> Result<Option<Found>> {
    let answer = fetch(&format!("find/{id}"), &[("external_source", "imdb_id"), LANGUAGE]).await?;
    Ok(read_found(&answer[format!("{}_results", get_kind(series))][0]))
}

/// The best known ones, each with IMDb's number. Those without are left out.
pub async fn search(series: bool, title: &str) -> Result<Vec<(String, Found)>> {
    let kind = get_kind(series);
    let answer = fetch(&format!("search/{kind}"), &[("query", title), LANGUAGE]).await?;
    let mut asking = JoinSet::new();
    for (place, found) in read_list(&answer).into_iter().take(MAX_TITLES).enumerate() {
        asking.spawn(async move { (place, get_imdb_id(kind, found.number).await, found) });
    }
    let mut titles = asking.join_all().await;
    titles.sort_by_key(|x| x.0);
    Ok(titles.into_iter().filter_map(|(_, id, found)| Some((id.ok()??, found))).collect())
}

async fn get_imdb_id(kind: &str, number: i64) -> Result<Option<String>> {
    Ok(read_text(&fetch(&format!("{kind}/{number}/external_ids"), &[]).await?["imdb_id"]))
}

/// Everything but the episodes.
pub async fn get_details(series: bool, number: i64) -> Result<Details> {
    let kind = get_kind(series);
    // Of a show, `credits` only has who is in the last season.
    let parts = if series { "aggregate_credits,content_ratings" } else { "credits,release_dates" };
    let parts = format!("videos,images,external_ids,{parts}");
    let options = [("append_to_response", parts.as_str()), ("include_image_language", "en,null"), LANGUAGE];
    Ok(read(&fetch(&format!("{kind}/{number}"), &options).await?))
}

pub async fn get_episodes(number: i64) -> Result<Vec<EpisodeDetails>> {
    let path = format!("tv/{number}");
    let ask = async |seasons: &[i64]| {
        let parts: Vec<String> = seasons.iter().map(|x| format!("season/{x}")).collect();
        fetch(&path, &[("append_to_response", &parts.join(",")), LANGUAGE]).await
    };
    // Those that aren't there are left out of the answer.
    let first: Vec<i64> = (1..=SEASONS_AT_ONCE).collect();
    let answer = ask(&first).await?;
    let others = answer["seasons"].as_array().into_iter().flatten().filter_map(|x| x["season_number"].as_i64());
    let others: Vec<i64> = others.filter(|x| !first.contains(x)).collect();
    let mut episodes = read_episodes(&answer);
    for seasons in others.chunks(SEASONS_AT_ONCE as usize) {
        episodes.extend(read_episodes(&ask(seasons).await?));
    }
    Ok(episodes)
}

/// What many people look at this week, the most popular first.
pub async fn get_popular(series: bool) -> Result<Vec<Credit>> {
    let mut asking = JoinSet::new();
    for page in 1..=POPULAR_PAGES {
        let path = format!("trending/{}/week", get_kind(series));
        asking.spawn(async move { (page, fetch(&path, &[("page", &page.to_string()), LANGUAGE]).await) });
    }
    let mut pages = asking.join_all().await;
    pages.sort_by_key(|x| x.0);
    let mut titles = Vec::new();
    for (_, page) in pages {
        titles.extend(read_list(&page?).into_iter().map(|x| Credit { title: x.title, year: x.year, series }));
    }
    Ok(titles)
}

/// Those with every word that was looked for in their name, the best known first.
pub async fn find_people(query: &str) -> Result<Vec<Actor>> {
    Ok(read_people(&fetch("search/person", &[("query", query), LANGUAGE]).await?, query))
}

/// The films and shows that someone plays in.
pub async fn get_credits(person: i64) -> Result<Vec<Credit>> {
    Ok(read_credits(&fetch(&format!("person/{person}/combined_credits"), &[LANGUAGE]).await?))
}

pub async fn get_person(person: i64) -> Result<Person> {
    Ok(read_person(&fetch(&format!("person/{person}"), &[LANGUAGE]).await?))
}

async fn fetch(path: &str, options: &[(&str, &str)]) -> Result<Value> {
    let key = KEY.context("There is no key for TMDB")?;
    let mut url = Url::parse_with_params(&format!("{TMDB}/{path}"), options)?;
    // TMDB gives two: a short key and a long token.
    let long = key.len() > 40;
    if !long {
        url.query_pairs_mut().append_pair("api_key", key);
    }
    let client = details::get_client(TMDB)?;
    let ask = async || {
        let request = client.get(url.clone());
        if long { request.bearer_auth(key) } else { request }.send().await
    };
    let answer = async {
        let mut response = ask().await?;
        // It allows about 40 a second.
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            tokio::time::sleep(Duration::from_secs(2)).await;
            response = ask().await?;
        }
        response.error_for_status()?.json().await
    };
    // The address may have the key in it, which shouldn't be in the log.
    answer.await.map_err(|e: reqwest::Error| e.without_url().into())
}

fn read_text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|x| !x.is_empty()).map(str::to_string)
}

fn read_picture(path: &Value, size: &str) -> Option<String> {
    read_text(path).map(|x| format!("{PICTURES}/{size}{x}"))
}

fn read_names(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(|x| read_text(&x["name"])).collect()
}

fn read_year(date: &Value) -> Option<i32> {
    date.as_str()?.get(..4)?.parse().ok()
}

/// Films have a title, shows have a name.
fn read_title(item: &Value) -> Option<String> {
    read_text(&item["title"]).or(read_text(&item["name"]))
}

fn read_first_year(item: &Value) -> Option<i32> {
    read_year(&item["release_date"]).or(read_year(&item["first_air_date"]))
}

fn read_rating(item: &Value) -> Option<String> {
    item["vote_average"].as_f64().filter(|x| *x > 0.0).map(|x| format!("{x:.1}"))
}

fn read_found(item: &Value) -> Option<Found> {
    Some(Found {
        number: item["id"].as_i64()?,
        title: read_title(item)?,
        year: read_first_year(item),
        rating: read_rating(item),
        poster: read_picture(&item["poster_path"], "w500"),
    })
}

fn read_list(answer: &Value) -> Vec<Found> {
    answer["results"].as_array().into_iter().flatten().filter_map(read_found).collect()
}

/// Finds the right one among the results. Rather none than a wrong one.
fn pick(answer: &Value, title: &str, year: Option<i32>) -> Option<Found> {
    let wanted = simplify(title);
    let score = |item: &Value| {
        let released = read_first_year(item);
        let apart = match (year, released) {
            (Some(year), Some(released)) => (year - released).abs(),
            (Some(_), None) => return None,
            (None, _) => 0,
        };
        let names = [read_title(item), read_text(&item["original_title"]), read_text(&item["original_name"])];
        let names: Vec<String> = names.iter().flatten().map(|x| simplify(x)).filter(|x| !x.is_empty()).collect();
        let same = names.contains(&wanted);
        let similar = names.iter().any(|x| x.starts_with(&wanted) || wanted.starts_with(x));
        match (same, apart) {
            (true, 0) => Some(0),
            (true, 1) => Some(1),
            (false, 0) if similar && year.is_some() => Some(2),
            _ => None,
        }
    };
    let results = answer["results"].as_array()?.iter();
    // The first of the best, as TMDB puts the best known one first.
    results.filter_map(|x| Some((score(x)?, x))).min_by_key(|x| x.0).and_then(|x| read_found(x.1))
}

/// The best one comes first. Those without a language have no text on them.
fn read_artwork(list: &Value, language: Option<&str>, size: &str) -> Option<String> {
    // Drawings (svg) can't be cut to size.
    let fits = |x: &&Value| x["iso_639_1"].as_str() == language && !x["file_path"].as_str().unwrap_or(".svg").ends_with(".svg");
    list.as_array()?.iter().find(fits).and_then(|x| read_picture(&x["file_path"], size))
}

/// By kind, and of each kind the official ones first.
fn read_videos(list: &Value) -> Vec<Video> {
    let mut found: Vec<_> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["site"] == "YouTube")
        .filter_map(|x| {
            let place = VIDEOS.iter().position(|(kind, _)| x["type"] == *kind)?;
            let video = Video { id: read_text(&x["key"])?, name: read_text(&x["name"])?, kind: VIDEOS[place].1.to_string() };
            Some(((place, x["official"] != true), video))
        })
        .collect();
    found.sort_by_key(|x| x.0);
    let mut count = [0; VIDEOS.len()];
    found.retain(|((place, _), _)| {
        count[*place] += 1;
        count[*place] <= MAX_VIDEOS
    });
    found.into_iter().map(|x| x.1).collect()
}

fn read(answer: &Value) -> Details {
    let film = &answer["credits"];
    let crew = film["crew"].as_array().into_iter().flatten();
    let mut directors: Vec<String> = crew.filter(|x| x["job"] == "Director").filter_map(|x| read_text(&x["name"])).collect();
    if directors.is_empty() {
        directors = read_names(&answer["created_by"]);
    }
    let actors = read_actors(if film.is_null() { &answer["aggregate_credits"]["cast"] } else { &film["cast"] });
    let videos = read_videos(&answer["videos"]["results"]);
    let backdrops = &answer["images"]["backdrops"];
    let clean = read_artwork(backdrops, None, "w1280");
    let titled = if clean.is_none() { read_artwork(backdrops, Some("en"), "w1280") } else { None };
    let first = read_first_year(answer);
    let over = ["Ended", "Canceled"].iter().any(|x| answer["status"] == *x);
    let last = read_year(&answer["last_air_date"]).filter(|_| over);
    Details {
        title: read_title(answer).unwrap_or_default(),
        year: first.map(|first| match last.filter(|x| *x > first) {
            Some(last) => format!("{first}–{last}"),
            None => first.to_string(),
        }),
        ended: last,
        description: read_text(&answer["overview"]),
        rating: read_rating(answer),
        age: read_age(answer),
        minutes: answer["runtime"].as_i64().or(answer["episode_run_time"][0].as_i64()).filter(|x| *x > 0),
        genres: read_names(&answer["genres"]),
        cast: actors.iter().map(|x| x.name.clone()).collect(),
        actors,
        directors,
        country: read_text(&answer["production_countries"][0]["name"]),
        poster: read_picture(&answer["poster_path"], "w500"),
        titled: titled.is_some(),
        background: clean.or(titled),
        logo: read_artwork(&answer["images"]["logos"], Some("en"), "w500"),
        trailer: videos.first().filter(|x| x.kind == TRAILER).map(|x| x.id.clone()),
        videos,
        imdb_id: read_text(&answer["external_ids"]["imdb_id"]),
        tmdb: answer["id"].as_i64(),
        episodes: Vec::new(),
    }
}

/// A film has one for each time that it came out, a show just one.
fn read_age(answer: &Value) -> Option<Age> {
    let from = |country: &str| -> Vec<&str> {
        let lists = [&answer["release_dates"]["results"], &answer["content_ratings"]["results"]];
        let own = lists.into_iter().filter_map(Value::as_array).flatten().filter(|x| x["iso_3166_1"] == country);
        own.flat_map(|x| {
            let dates = x["release_dates"].as_array().into_iter().flatten().filter_map(|x| x["certification"].as_str());
            dates.chain(x["rating"].as_str())
        })
        .collect()
    };
    age::choose(&from("GB"), &from("US"))
}

fn read_actors(cast: &Value) -> Vec<Actor> {
    let mut seen = HashSet::new();
    let read = |x: &Value| {
        let name = read_text(&x["name"])?;
        // Some play more than one.
        seen.insert(name.clone()).then(|| Actor {
            id: x["id"].as_i64(),
            name,
            character: read_text(&x["character"]).or(read_text(&x["roles"][0]["character"])),
            photo: read_picture(&x["profile_path"], "w185"),
        })
    };
    cast.as_array().into_iter().flatten().filter_map(read).take(MAX_CAST).collect()
}

fn read_person(answer: &Value) -> Person {
    Person {
        description: read_text(&answer["biography"]),
        photo: read_picture(&answer["profile_path"], "h632"),
        born: read_text(&answer["birthday"]),
        died: read_text(&answer["deathday"]),
        birthplace: read_text(&answer["place_of_birth"]),
    }
}

fn read_episodes(answer: &Value) -> Vec<EpisodeDetails> {
    let seasons = answer.as_object().into_iter().flatten().filter(|x| x.0.starts_with("season/"));
    let episodes = seasons.flat_map(|x| x.1["episodes"].as_array().into_iter().flatten());
    let read = |x: &Value| {
        Some(EpisodeDetails {
            season: x["season_number"].as_i64()?,
            episode: x["episode_number"].as_i64()?,
            title: read_text(&x["name"]),
            description: read_text(&x["overview"]),
            image: read_picture(&x["still_path"], "w500"),
            released: read_text(&x["air_date"]),
        })
    };
    episodes.filter_map(read).collect()
}

fn read_people(answer: &Value, query: &str) -> Vec<Actor> {
    let query = simplify(query);
    let mut seen = HashSet::new();
    let people = answer["results"].as_array().into_iter().flatten().filter(|x| x["known_for_department"] == "Acting");
    let read = |x: &Value| {
        let name = read_text(&x["name"])?;
        let simple = simplify(&name);
        let fits = query.split(' ').all(|x| simple.split(' ').any(|word| word == x));
        // The same name again is somebody less known.
        (fits && seen.insert(simple)).then(|| Actor {
            id: x["id"].as_i64(),
            name,
            character: None,
            photo: read_picture(&x["profile_path"], "w185"),
        })
    };
    people.filter_map(read).take(MAX_FOUND).collect()
}

fn read_credits(answer: &Value) -> Vec<Credit> {
    let plays = |x: &&Value| {
        let character = x["character"].as_str().unwrap_or_default();
        let genres = x["genre_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64);
        !["Self", "Himself", "Herself"].iter().any(|x| character.starts_with(x))
            && !genres.into_iter().any(|x| AS_THEMSELVES.contains(&x))
            // Only seen once in a show.
            && x["episode_count"].as_i64() != Some(1)
    };
    let read = |x: &Value| Some(Credit { title: read_title(x)?, year: read_first_year(x), series: x["media_type"] == "tv" });
    answer["cast"].as_array().into_iter().flatten().filter(plays).filter_map(read).collect()
}

#[cfg(test)]
mod test_tmdb {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_person() {
        let person = read_person(&json!({"biography": "", "birthday": "1940-04-25", "deathday": null, "profile_path": "/a.jpg"}));
        assert_eq!((person.description, person.died, person.birthplace), (None, None, None));
        assert_eq!((person.born.as_deref(), person.photo.as_deref()), (Some("1940-04-25"), Some("https://image.tmdb.org/t/p/h632/a.jpg")));
    }

    #[test]
    fn leaves_room_for_every_kind_of_video() {
        let video = |kind: &str, i: i32| json!({"site": "YouTube", "type": kind, "key": format!("{kind}{i}"), "name": "A"});
        let mut list: Vec<_> = (0..20).map(|i| video("Teaser", i)).collect();
        list.push(video("Featurette", 0));
        let found = read_videos(&json!(list));
        assert_eq!((found.len(), found[6].kind.as_str()), (MAX_VIDEOS + 1, "Extra"));
    }

    #[test]
    fn reads_a_film() {
        let found = read(&json!({
            "id": 5, "title": "It", "overview": "About it", "release_date": "2026-05-15", "runtime": 109, "genres": [{"name": "Horror"}],
            "poster_path": "/p.jpg", "vote_average": 7.06, "external_ids": {"imdb_id": "tt1"},
            "credits": {
                "cast": [{"id": 1, "name": "Ann", "character": "Bea", "profile_path": "/a.jpg"}, {"name": "Ann", "character": "Twin of Bea"}, {"name": "Cat"}],
                "crew": [{"name": "Bob", "job": "Editor"}, {"name": "Cy", "job": "Director"}],
            },
            "videos": {"results": [{"site": "YouTube", "type": "Clip", "key": "a", "name": "A"},
                {"site": "YouTube", "type": "Trailer", "key": "b", "name": "B"}, {"site": "Vimeo", "type": "Trailer", "key": "d", "name": "D"},
                {"site": "YouTube", "type": "Trailer", "key": "c", "name": "C", "official": true}]},
            "images": {
                "backdrops": [{"file_path": "/title.jpg", "iso_639_1": "en"}, {"file_path": "/clean.jpg", "iso_639_1": null}],
                "logos": [{"file_path": "/a.svg", "iso_639_1": "en"}, {"file_path": "/none.png", "iso_639_1": null}, {"file_path": "/b.png", "iso_639_1": "en"}],
            },
            "release_dates": {"results": [
                {"iso_3166_1": "US", "release_dates": [{"certification": "R"}]},
                {"iso_3166_1": "GB", "release_dates": [{"certification": ""}, {"certification": "15"}]},
            ]},
        }));
        assert_eq!((found.year.as_deref(), found.minutes, found.rating.as_deref()), (Some("2026"), Some(109), Some("7.1")));
        assert_eq!((found.cast, found.directors), (vec!["Ann".into(), "Cat".into()], vec!["Cy".to_string()]));
        assert_eq!((found.actors[0].character.as_deref(), found.actors[0].photo.as_deref()), (Some("Bea"), Some("https://image.tmdb.org/t/p/w185/a.jpg")));
        assert_eq!((found.trailer.as_deref(), found.age.unwrap().label.as_str()), (Some("c"), "15"));
        assert_eq!(found.videos.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["c", "b", "a"]);
        assert_eq!((found.background.as_deref(), found.titled), (Some("https://image.tmdb.org/t/p/w1280/clean.jpg"), false));
        assert_eq!(found.logo.as_deref(), Some("https://image.tmdb.org/t/p/w500/b.png"));
        assert!(read(&json!({"images": {"backdrops": [{"file_path": "/title.jpg", "iso_639_1": "en"}]}})).titled);
        assert!(!read(&json!({})).titled);
    }

    #[test]
    fn reads_a_show() {
        let show = |status: &str| {
            read(&json!({
                "name": "It", "first_air_date": "2008-01-20", "last_air_date": "2013-09-29", "status": status, "created_by": [{"name": "Vince"}],
                "aggregate_credits": {"cast": [{"name": "Ann", "roles": [{"character": "Bea"}]}]},
                "content_ratings": {"results": [{"iso_3166_1": "GB", "rating": "18"}]},
            }))
        };
        let over = show("Ended");
        assert_eq!((over.year.as_deref(), over.ended, over.directors), (Some("2008–2013"), Some(2013), vec!["Vince".to_string()]));
        assert_eq!((over.actors[0].character.as_deref(), over.age.unwrap().label.as_str()), (Some("Bea"), "18"));
        let running = show("Returning Series");
        assert_eq!((running.year.as_deref(), running.ended), (Some("2008"), None));
        let episodes = read_episodes(&json!({"id": 1, "season/2": {"episodes": [{"season_number": 2, "episode_number": 3, "name": "Three"}]}}));
        assert_eq!((episodes.len(), episodes[0].episode, episodes[0].title.as_deref()), (1, 3, Some("Three")));
    }

    #[test]
    fn picks_the_right_film() {
        let answer = json!({"results": [
            {"id": 1, "title": "Body Doubles", "release_date": "2006-01-01"},
            {"id": 2, "title": "Body Double", "release_date": "1984-10-26"},
            {"id": 3, "title": "Body Double", "release_date": "2010-01-01"},
            {"id": 4, "title": "Money Heist", "original_title": "La casa de papel", "release_date": "2017-01-01"},
        ]});
        let pick = |title, year| pick(&answer, title, year).map(|x| x.number);
        assert_eq!(pick("Body Double", Some(1984)), Some(2));
        assert_eq!(pick("body double", Some(2011)), Some(3));
        assert_eq!(pick("Body Double", None), Some(2));
        assert_eq!(pick("Body Double", Some(1990)), None);
        assert_eq!(pick("Something else", Some(1984)), None);
        assert_eq!(pick("La Casa de Papel", None), Some(4));
    }

    #[test]
    fn finds_people_by_whole_words() {
        let person = |id: i64, name: &str, department: &str| json!({"id": id, "name": name, "known_for_department": department});
        let answer = json!({"results": [
            person(1, "Tom Hanks", "Acting"), person(2, "Drew Hanks", "Acting"), person(3, "Tom Hanks", "Acting"),
            person(4, "Tim Hankson", "Acting"), person(5, "Jim Hanks", "Directing"),
        ]});
        let ids = |query: &str| read_people(&answer, query).iter().map(|x| x.id.unwrap()).collect::<Vec<_>>();
        assert_eq!(ids("hanks"), [1, 2]);
        assert_eq!(ids("tom hanks"), [1]);
        assert!(ids("tom han").is_empty());
    }

    #[test]
    fn leaves_out_where_they_are_themselves() {
        let answer = json!({"cast": [
            {"media_type": "movie", "title": "Heat", "release_date": "1995-12-15", "character": "Vincent", "genre_ids": [80]},
            {"media_type": "tv", "name": "The Oscars", "character": "Self", "episode_count": 8},
            {"media_type": "tv", "name": "Tonight", "character": "", "episode_count": 3, "genre_ids": [10767]},
            {"media_type": "tv", "name": "N.Y.P.D.", "character": "John", "episode_count": 1},
            {"media_type": "tv", "name": "Hunters", "first_air_date": "2020-02-21", "character": "Meyer", "episode_count": 18},
        ]});
        let credit = |title: &str, year, series| Credit { title: title.into(), year: Some(year), series };
        assert_eq!(read_credits(&answer), [credit("Heat", 1995, false), credit("Hunters", 2020, true)]);
    }
}
