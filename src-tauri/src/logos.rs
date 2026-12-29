//! Logos of TV channels, to choose from. They come from iptv-org (github.com/iptv-org/database), a list that is in the public domain,
//! and from the user's own playlists. Nothing about what is searched is sent anywhere: the whole list is fetched, and kept for a week.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{Duration, SystemTime},
};

use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::Mutex;
use url::Url;

use crate::{app_dirs, log, sql};

const CHANNELS: &str = "https://iptv-org.github.io/api/channels.json";
const LOGOS: &str = "https://iptv-org.github.io/api/logos.json";
const FILE: &str = "logos.json";
const KEEP_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(60);
const MOST: usize = 90;
/// Refuses the United Kingdom, where it sends a purple picture that says so instead of the logo.
const REFUSES: &str = "imgur.com";
const SMALLEST: u32 = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Logo {
    pub name: String,
    /// Such as "UK". Nothing when it's from the playlist.
    pub country: Option<String>,
    pub image: String,
}

/// What is kept of the list.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    #[serde(flatten)]
    logo: Logo,
    /// What else it's called.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    also: Vec<String>,
}

#[derive(Deserialize)]
struct ListedChannel {
    id: String,
    name: String,
    #[serde(default)]
    alt_names: Vec<String>,
    country: String,
    #[serde(default)]
    is_nsfw: bool,
}

#[derive(Deserialize)]
struct ListedLogo {
    channel: String,
    url: String,
    width: Option<f64>,
}

/// One at a time, so it's never fetched twice.
static LOOKING: Mutex<()> = Mutex::const_new(());

pub async fn search(query: String) -> Result<Vec<Logo>> {
    let _turn = LOOKING.lock().await;
    let own = tauri::async_runtime::spawn_blocking(get_own).await?.unwrap_or_else(|e| {
        log::log(format!("No logos from the playlists: {e:#}"));
        Vec::new()
    });
    let known = get_list().await;
    // Those from the playlist are better than nothing.
    let known = if own.is_empty() { known? } else { known.unwrap_or_else(|e| {
        log::log(format!("No list of logos: {e:#}"));
        Vec::new()
    }) };
    Ok(tauri::async_runtime::spawn_blocking(move || pick(own.into_iter().chain(known), &query)).await?)
}

fn get_own() -> Result<Vec<Known>> {
    let own = sql::get_logos()?.into_iter().filter(|(_, image)| can_be_used(image));
    Ok(own.map(|(name, image)| Known { logo: Logo { name, country: None, image }, also: Vec::new() }).collect())
}

fn can_be_used(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else { return false };
    let host = url.host_str().unwrap_or_default();
    ["http", "https"].contains(&url.scheme()) && host != REFUSES && !host.ends_with(&format!(".{REFUSES}"))
}

async fn get_list() -> Result<Vec<Known>> {
    let path = app_dirs::project_dirs()?.cache_dir().join(FILE);
    let kept = read(path.clone()).await;
    let age = std::fs::metadata(&path).and_then(|x| x.modified()).ok().and_then(|x| SystemTime::now().duration_since(x).ok());
    if let Some(list) = &kept
        && age.is_some_and(|x| x < KEEP_FOR)
    {
        return Ok(list.clone());
    }
    match fetch_list().await {
        Ok(list) => {
            if let Err(e) = std::fs::write(&path, serde_json::to_vec(&list)?) {
                log::log(format!("Failed to keep the list of logos: {e}"));
            }
            Ok(list)
        }
        // An old one is fine too.
        Err(e) => kept.ok_or(e),
    }
}

async fn read(path: PathBuf) -> Option<Vec<Known>> {
    tauri::async_runtime::spawn_blocking(move || serde_json::from_slice(&std::fs::read(path).ok()?).ok()).await.ok()?
}

async fn fetch_list() -> Result<Vec<Known>> {
    let client = crate::vpn::client()?.timeout(TIMEOUT).build()?;
    let (channels, logos) = tokio::try_join!(fetch::<Vec<ListedChannel>>(&client, CHANNELS), fetch::<Vec<ListedLogo>>(&client, LOGOS))?;
    Ok(combine(channels, logos))
}

async fn fetch<T: DeserializeOwned>(client: &Client, address: &str) -> Result<T> {
    let answer = client.get(address).send().await?.error_for_status()?;
    answer.json().await.context("the list of logos can't be read")
}

fn combine(channels: Vec<ListedChannel>, logos: Vec<ListedLogo>) -> Vec<Known> {
    let channels: HashMap<String, ListedChannel> =
        channels.into_iter().filter(|x| !x.is_nsfw).map(|x| (x.id.clone(), x)).collect();
    let usable = logos.into_iter().filter(|x| can_be_used(&x.url) && x.width.is_none_or(|width| width >= f64::from(SMALLEST)));
    usable
        .filter_map(|logo| {
            let channel = channels.get(&logo.channel)?;
            let country = Some(channel.country.clone());
            Some(Known { logo: Logo { name: channel.name.clone(), country, image: logo.url }, also: channel.alt_names.clone() })
        })
        .collect()
}

/// "Sky Sports+ F1" is sky, sports+ and f1.
fn split(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('&', " and ");
    text.split(|c: char| !c.is_alphanumeric() && c != '+').filter(|x| !x.is_empty()).map(str::to_string).collect()
}

/// How well a name fits, the lowest first: words that are missing, whether it's another name, whether it begins with something else, and
/// how many words it has.
pub type Score = (usize, bool, bool, usize);

/// The name of a channel that someone looks for.
pub struct Wanted {
    words: Vec<String>,
    joined: String,
}

impl Wanted {
    /// Nothing without any words.
    pub fn new(query: &str) -> Option<Self> {
        let words = split(query);
        let joined = words.concat();
        (!words.is_empty()).then_some(Self { words, joined })
    }

    /// "ITV 1" also fits ITV1. Nothing when it's something else.
    pub fn score(&self, name: &str) -> Option<Score> {
        let Self { words, joined: wanted } = self;
        // One word may be missing: "Sky Sports Cricket Extra" still finds Sky Sports Cricket.
        let missing_at_most = if words.len() > 2 { 1 } else { 0 };
        let parts = split(name);
        let joined = parts.concat();
        let missing = words.iter().filter(|word| {
            // "1" isn't in "10", but "itv" is in "itv1".
            let is_number = word.bytes().all(|x| x.is_ascii_digit());
            let fits = |part: &String| match is_number {
                true => part.trim_start_matches(|c: char| !c.is_ascii_digit()) == word.as_str(),
                false => part.contains(word.as_str()),
            };
            // "skysports" is "Sky Sports" too.
            !parts.iter().any(fits) && !(words.len() == 1 && joined.starts_with(wanted))
        });
        let missing = missing.count();
        (missing <= missing_at_most).then(|| (missing, joined != *wanted, !joined.starts_with(wanted), parts.len()))
    }
}

/// The best first.
fn pick(logos: impl Iterator<Item = Known>, query: &str) -> Vec<Logo> {
    let Some(wanted) = Wanted::new(query) else { return Vec::new() };
    let mut found: Vec<_> = logos
        .filter_map(|x| {
            let best = std::iter::once(&x.logo.name).chain(&x.also).filter_map(|name| wanted.score(name)).min()?;
            let place = match x.logo.country.as_deref() {
                Some("UK") => 0,
                None => 1,
                _ => 2,
            };
            Some(((best.0, best.1, best.2, place, best.3), x.logo))
        })
        .collect();
    // With all words, or else those that miss one.
    let least = found.iter().map(|(score, _)| score.0).min().unwrap_or_default();
    found.retain(|(score, _)| score.0 == least);
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut seen = HashSet::new();
    found.into_iter().map(|(_, logo)| logo).filter(|x| seen.insert(x.image.clone())).take(MOST).collect()
}

#[cfg(test)]
mod test_logos {
    use super::*;

    fn known(name: &str, country: Option<&str>, image: &str) -> Known {
        let logo = Logo { name: name.into(), country: country.map(str::to_string), image: format!("https://a.example/{image}.png") };
        Known { logo, also: Vec::new() }
    }

    fn find(query: &str) -> Vec<String> {
        let all = [
            known("Sky Sports Cricket", Some("IE"), "1"),
            known("Sky Sports Cricket", Some("UK"), "2"),
            known("Sky Sports Cricket FHD", None, "3"),
            known("Sky Sports Football", Some("UK"), "4"),
            known("ITV1", Some("UK"), "5"),
            known("ITV10", Some("UK"), "6"),
            known("WPMI-TV 44.1", Some("US"), "7"),
            known("Sky Sports Cricket", None, "2"),
        ];
        pick(all.into_iter(), query).into_iter().map(|x| x.image.replace("https://a.example/", "").replace(".png", "")).collect()
    }

    #[test]
    fn best_first() {
        assert_eq!(find("sky sports cricket"), ["2", "1", "3"]);
        assert_eq!(find("Sky Sports Cricket Extra"), ["2", "3", "1"]);
        assert_eq!(find("ITV 1"), ["5"]);
        assert_eq!(find("itv"), ["5", "6"]);
        assert_eq!(find("skysportsfootball"), ["4"]);
        assert!(find("curling").is_empty());
        assert!(find(" - ").is_empty());
    }

    #[test]
    fn leaves_out_what_cant_be_shown() {
        let channels = r#"[{"id":"A.uk","name":"A","alt_names":[],"country":"UK","is_nsfw":false},{"id":"B.uk","name":"B","country":"UK","is_nsfw":true}]"#;
        let logos = r#"[{"channel":"A.uk","url":"https://i.imgur.com/a.png","width":512},{"channel":"A.uk","url":"https://b.example/a.png","width":512},
            {"channel":"A.uk","url":"https://b.example/tiny.png","width":20},{"channel":"B.uk","url":"https://b.example/b.png","width":512}]"#;
        let list = combine(serde_json::from_str(channels).unwrap(), serde_json::from_str(logos).unwrap());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].logo.image, "https://b.example/a.png");
    }

    #[tokio::test]
    #[ignore = "uses the internet"]
    async fn real_list() {
        let list = fetch_list().await.unwrap();
        println!("{} logos, {} KB", list.len(), serde_json::to_vec(&list).unwrap().len() / 1024);
        for query in ["Sky Sports Cricket", "BBC One", "TNT Sports 1", "ITV 1", "Sky Sports F1", "Film4"] {
            let found = pick(list.iter().cloned(), query);
            println!("{query}: {} {:?}", found.len(), found.iter().take(3).map(|x| (&x.name, &x.country)).collect::<Vec<_>>());
        }
    }
}
