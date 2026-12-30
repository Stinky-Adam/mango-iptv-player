//! The age rating of a film: the British one, or else the American one. From Wikidata, which is free, without a key. It only gets the IMDb
//! number. It has no ratings of shows, so those only have one when the provider says so.

use std::time::Duration;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::details::{self, Details};

const WIKIDATA: &str = "https://query.wikidata.org/sparql";
/// Wikidata asks programs to say how to reach their maker (https://w.wiki/EuL), and refuses those that don't when they come from a VPN.
const DESCRIPTION: &str =
    concat!("MangoIPTVPlayer/", env!("CARGO_PKG_VERSION"), " (https://github.com/Stinky-Adam/mango-iptv-player)");
const TIMEOUT: Duration = Duration::from_secs(12);

/// From everyone to adults only.
const BRITISH: [&str; 5] = ["U", "PG", "12", "15", "18"];
const AMERICAN: [&str; 5] = ["G", "PG", "PG-13", "R", "NC-17"];
const AMERICAN_TV: [&str; 6] = ["TV-Y", "TV-Y7", "TV-G", "TV-PG", "TV-14", "TV-MA"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Age {
    /// As it's written on the badge, such as "15" or "PG-13".
    pub label: String,
    /// "UK" or "US". Nothing when only the provider knows.
    pub country: Option<String>,
}

pub async fn get(imdb_id: &str) -> Result<Option<Age>> {
    // It goes in the question, so nothing else may be in there.
    if !imdb_id.strip_prefix("tt").is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())) {
        bail!("Not an IMDb number");
    }
    let key = format!("age:{imdb_id}");
    if let Some(saved) = details::load(&key)? {
        return Ok(saved.age);
    }
    // P345 is the IMDb number, P2629 the British rating and P1657 the American one.
    let question = format!(
        "SELECT ?from ?label WHERE {{ ?film wdt:P345 \"{imdb_id}\" . VALUES ?from {{ wdt:P2629 wdt:P1657 }} ?film ?from ?rating .
         ?rating rdfs:label ?label FILTER(lang(?label) = \"en\") }}"
    );
    let answer: Value = crate::vpn::client_for(WIKIDATA)?
        .user_agent(DESCRIPTION)
        .timeout(TIMEOUT)
        .build()?
        .get(Url::parse_with_params(WIKIDATA, [("query", question.as_str()), ("format", "json")])?)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let age = read(&answer);
    // Without the number it's asked again sooner, as someone may add it.
    let imdb_id = age.as_ref().map(|_| imdb_id.to_string());
    details::save(&key, &Details { age: age.clone(), imdb_id, ..Default::default() });
    Ok(age)
}

/// The strictest one, as some films have several versions.
fn read(answer: &Value) -> Option<Age> {
    let found: Vec<(&str, String)> = answer["results"]["bindings"]
        .as_array()?
        .iter()
        .filter_map(|x| {
            let label = x["label"]["value"].as_str()?.trim_end_matches(" certificate");
            Some((x["from"]["value"].as_str()?, label.to_string()))
        })
        .collect();
    let strictest = |property: &str, all: &[&str], country: &str| {
        found
            .iter()
            .filter(|x| x.0.ends_with(property))
            .filter_map(|x| all.iter().position(|label| *label == at_home(&x.1)))
            .max()
            .map(|place| Age { label: all[place].to_string(), country: Some(country.to_string()) })
    };
    strictest("/P2629", &BRITISH, "UK").or_else(|| strictest("/P1657", &AMERICAN, "US"))
}

/// 12A is only for the cinema.
fn at_home(label: &str) -> &str {
    if label == "12A" { "12" } else { label }
}

/// What a provider gives is anything from "PG-13" or "Rated R for violence" to "0".
pub fn read_provided(text: &str) -> Option<Age> {
    let text = text.trim();
    let text = text.strip_prefix("Rated ").unwrap_or(text);
    let word = at_home(text.split_whitespace().next()?.trim_end_matches(','));
    let known = BRITISH.iter().chain(&AMERICAN).chain(&AMERICAN_TV).find(|x| x.eq_ignore_ascii_case(word));
    let label = match known {
        Some(label) => label.to_string(),
        None => {
            let years: u8 = word.trim_end_matches('+').parse().ok().filter(|x| (1..=21).contains(x))?;
            format!("{years}+")
        }
    };
    Some(Age { label, country: None })
}

#[cfg(test)]
mod test_age {
    use super::*;
    use serde_json::json;

    fn answer(found: &[(&str, &str)]) -> Value {
        let found: Vec<Value> = found
            .iter()
            .map(|(from, label)| {
                json!({"from": {"value": format!("http://www.wikidata.org/prop/direct/{from}")}, "label": {"value": label}})
            })
            .collect();
        json!({"results": {"bindings": found}})
    }

    #[test]
    fn prefers_the_british_one() {
        let label = |found| read(&answer(found)).map(|x| (x.label, x.country.unwrap()));
        let expect = |label: &str, country: &str| Some((label.to_string(), country.to_string()));
        assert_eq!(label(&[("P1657", "R"), ("P2629", "15 certificate")]), expect("15", "UK"));
        assert_eq!(label(&[("P2629", "12A certificate")]), expect("12", "UK"));
        assert_eq!(label(&[("P2629", "15 certificate"), ("P2629", "18 certificate")]), expect("18", "UK"));
        assert_eq!(label(&[("P2629", "something new"), ("P1657", "PG-13")]), expect("PG-13", "US"));
        assert_eq!(label(&[]), None);
        assert_eq!(read(&json!({})), None);
    }

    #[test]
    fn reads_what_providers_write() {
        let label = |text| read_provided(text).map(|x| x.label);
        assert_eq!(label("PG-13").as_deref(), Some("PG-13"));
        assert_eq!(label("Rated R for violence").as_deref(), Some("R"));
        assert_eq!(label("tv-ma").as_deref(), Some("TV-MA"));
        assert_eq!(label("15").as_deref(), Some("15"));
        assert_eq!(label("16").as_deref(), Some("16+"));
        assert_eq!(label("16+").as_deref(), Some("16+"));
        for nothing in ["0", "", "N/A", "Not Rated", "2016"] {
            assert_eq!(label(nothing), None, "{nothing}");
        }
    }

    /// `cargo test real_ages -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn real_ages() {
        for (film, id) in [("Heat", "tt0113277"), ("Paddington", "tt1109624"), ("Toy Story", "tt0114709"), ("Breaking Bad", "tt0903747")] {
            println!("{film}: {:?}", get(id).await.unwrap());
        }
    }
}
