//! Information about films and shows from TMDB, if the user chose that. Also wide pictures without text on them, and titles as pictures to put on top:
//! people vote there for the best ones, and say which language is on them.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::{
    cache,
    details::{self, Details},
    log::log,
    settings,
};

const TMDB: &str = "https://api.themoviedb.org/3";
const PICTURES: &str = "https://image.tmdb.org/t/p";
/// From tmdb-key.txt, which isn't in git (build.rs). Without it there's only Cinemeta's artwork.
const KEY: Option<&str> = option_env!("TMDB_KEY");
/// TMDB allows 6 months at most.
const KEEP_FOR: i64 = 30 * 24 * 60 * 60;
/// Of new titles, more is added later.
const KEEP_INCOMPLETE_FOR: i64 = 2 * 24 * 60 * 60;
const MAX_CAST: usize = 20;

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Artwork {
    pub picture: Option<String>,
    /// The title is part of the picture.
    pub titled: bool,
    pub logo: Option<String>,
    /// Such as "2026 · Drama".
    pub about: Option<String>,
}

/// Unless the user wants the provider's.
pub fn is_chosen() -> bool {
    KEY.is_some() && settings::get_settings().is_ok_and(|x| x.metadata_source.as_deref() != Some("provider"))
}

fn get_kind(series: bool) -> &'static str {
    if series { "tv" } else { "movie" }
}

/// By TMDB's own number. Nothing if it has none, or can't be asked.
pub async fn get_artwork(series: bool, number: Option<i64>) -> Result<Artwork> {
    let Some(number) = number.filter(|_| is_chosen()) else {
        return Ok(Artwork::default());
    };
    let kind = get_kind(series);
    let name = format!("tmdb artwork:{kind}:{number}");
    if let Some(known) = cache::recall(&name, |x: &Artwork| if x.titled || x.picture.is_none() || x.logo.is_none() { KEEP_INCOMPLETE_FOR } else { KEEP_FOR })? {
        return Ok(known);
    }
    match fetch(&format!("{kind}/{number}/images"), &[LANGUAGES]).await {
        Ok(answer) => {
            let artwork = choose(&answer);
            cache::remember(&name, &artwork)?;
            Ok(artwork)
        }
        Err(e) => {
            log(format!("No artwork from TMDB: {e:#}"));
            Ok(Artwork::default())
        }
    }
}

/// Everything about it. Without the number it's looked for by its title.
pub async fn get_details(series: bool, number: Option<i64>, title: &str, year: Option<i32>) -> Result<Option<Details>> {
    let kind = get_kind(series);
    let number = match number {
        Some(number) => number,
        None => match search(kind, title, year).await? {
            Some(number) => number,
            None => return Ok(None),
        },
    };
    let parts = ("append_to_response", "credits,videos,images,external_ids");
    let answer = fetch(&format!("{kind}/{number}"), &[parts, LANGUAGES, ("language", "en-US")]).await?;
    Ok(Some(read(&answer)))
}

async fn search(kind: &str, title: &str, year: Option<i32>) -> Result<Option<i64>> {
    let results = fetch(&format!("search/{kind}"), &[("query", title)]).await?;
    // Written like Cinemeta's, so the same rules choose the right one.
    let read = |x: &Value| {
        let (name, released) = (x["title"].as_str().or(x["name"].as_str())?, x["release_date"].as_str().or(x["first_air_date"].as_str())?);
        Some(json!({"name": name, "releaseInfo": released, "imdb_id": x["id"].as_i64()?.to_string()}))
    };
    let titles = results["results"].as_array().into_iter().flatten().filter_map(read).collect();
    Ok(details::pick(&titles, title, year).and_then(|x| x["imdb_id"].as_str()?.parse().ok()))
}

const LANGUAGES: (&str, &str) = ("include_image_language", "en,null");

async fn fetch(path: &str, options: &[(&str, &str)]) -> Result<Value> {
    let key = KEY.context("no key")?;
    let mut url = Url::parse_with_params(&format!("{TMDB}/{path}"), options)?;
    // TMDB gives two: a short key and a long token.
    let long = key.len() > 40;
    if !long {
        url.query_pairs_mut().append_pair("api_key", key);
    }
    let request = details::get_client(TMDB)?.get(url);
    let request = if long { request.bearer_auth(key) } else { request };
    // The address may have the key in it, which shouldn't be in the log.
    let answer = async { request.send().await?.error_for_status()?.json().await };
    answer.await.map_err(|e: reqwest::Error| e.without_url().into())
}

fn read(answer: &Value) -> Details {
    let text = |x: &Value| x.as_str().map(str::trim).filter(|x| !x.is_empty()).map(str::to_string);
    let names = |list: &Value| list.as_array().into_iter().flatten().filter_map(|x| text(&x["name"])).collect::<Vec<_>>();
    let crew = answer["credits"]["crew"].as_array().into_iter().flatten();
    let mut directors: Vec<String> = crew.filter(|x| x["job"] == "Director").filter_map(|x| text(&x["name"])).collect();
    if directors.is_empty() {
        directors = names(&answer["created_by"]);
    }
    let mut cast = names(&answer["credits"]["cast"]);
    cast.truncate(MAX_CAST);
    let videos = answer["videos"]["results"].as_array().into_iter().flatten();
    let trailers = videos.filter(|x| x["site"] == "YouTube" && x["type"] == "Trailer");
    let artwork = choose(&answer["images"]);
    Details {
        year: text(&answer["release_date"]).or(text(&answer["first_air_date"])).and_then(|x| x.get(..4).map(str::to_string)),
        description: text(&answer["overview"]),
        minutes: answer["runtime"].as_i64().or(answer["episode_run_time"][0].as_i64()).filter(|x| *x > 0),
        genres: names(&answer["genres"]),
        cast,
        directors,
        country: text(&answer["production_countries"][0]["name"]),
        poster: text(&answer["poster_path"]).map(|x| format!("{PICTURES}/w500{x}")),
        background: artwork.picture.map(|x| x.replace("/w780/", "/w1280/")),
        logo: artwork.logo,
        // The official one, or else the first.
        trailer: trailers.min_by_key(|x| x["official"] != true).and_then(|x| text(&x["key"])),
        imdb_id: text(&answer["external_ids"]["imdb_id"]),
        tmdb: answer["id"].as_i64(),
        ..Default::default()
    }
}

/// The best ones come first.
fn choose(answer: &Value) -> Artwork {
    let find = |list: &str, language: Option<&str>, size: &str| {
        let pictures = answer[list].as_array()?.iter();
        // Drawings (svg) can't be cut to size.
        let fits = |x: &&Value| x["iso_639_1"].as_str() == language && !x["file_path"].as_str().unwrap_or(".svg").ends_with(".svg");
        Some(format!("{PICTURES}/{size}{}", pictures.filter(fits).find_map(|x| x["file_path"].as_str())?))
    };
    let clean = find("backdrops", None, "w780");
    let titled = if clean.is_none() { find("backdrops", Some("en"), "w780") } else { None };
    Artwork {
        titled: titled.is_some(),
        picture: clean.or(titled),
        logo: find("logos", Some("en"), "w500"),
        about: None,
    }
}

#[cfg(test)]
mod test_artwork {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_it_knows() {
        let found = read(&json!({
            "overview": "About it", "release_date": "2026-05-15", "runtime": 109, "genres": [{"name": "Horror"}], "poster_path": "/p.jpg",
            "credits": {"cast": [{"name": "Ann"}], "crew": [{"name": "Bob", "job": "Editor"}, {"name": "Cy", "job": "Director"}]},
            "videos": {"results": [{"site": "YouTube", "type": "Clip", "key": "a"}, {"site": "YouTube", "type": "Trailer", "key": "b"}]},
            "images": {"backdrops": [{"file_path": "/b.jpg", "iso_639_1": null}], "logos": []}, "external_ids": {"imdb_id": "tt1"},
        }));
        assert_eq!((found.description.as_deref(), found.year.as_deref(), found.minutes), (Some("About it"), Some("2026"), Some(109)));
        assert_eq!((found.cast, found.directors, found.genres), (vec!["Ann".into()], vec!["Cy".into()], vec!["Horror".to_string()]));
        assert_eq!((found.trailer.as_deref(), found.imdb_id.as_deref()), (Some("b"), Some("tt1")));
        assert_eq!(found.background.as_deref(), Some("https://image.tmdb.org/t/p/w1280/b.jpg"));
    }

    #[test]
    fn prefers_pictures_without_text() {
        let answer = json!({
            "backdrops": [{"file_path": "/title.jpg", "iso_639_1": "en"}, {"file_path": "/clean.jpg", "iso_639_1": null}],
            "logos": [{"file_path": "/a.svg", "iso_639_1": "en"}, {"file_path": "/none.png", "iso_639_1": null}, {"file_path": "/b.png", "iso_639_1": "en"}],
        });
        let found = choose(&answer);
        assert_eq!(found.picture.unwrap(), "https://image.tmdb.org/t/p/w780/clean.jpg");
        assert_eq!(found.logo.unwrap(), "https://image.tmdb.org/t/p/w500/b.png");
        assert!(!found.titled);
        let found = choose(&json!({"backdrops": [{"file_path": "/title.jpg", "iso_639_1": "en"}], "logos": []}));
        assert_eq!((found.picture.as_deref(), found.titled, found.logo), (Some("https://image.tmdb.org/t/p/w780/title.jpg"), true, None));
        assert!(!choose(&json!({})).titled);
    }
}
