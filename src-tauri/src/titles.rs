//! Reads what providers put into the names of films and episodes.

use std::sync::LazyLock;

use regex::Regex;

static EPISODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?P<show>.+?)[\s\-–:.]*\bS(?P<season>\d{1,4})\s*[.\-]?\s*E(?P<episode>\d{1,4})\b")
        .unwrap()
});
/// A year at the end, like "Heat - 1995" or "Heat (1995)".
static YEAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?P<title>.+?)\s*(?:[-–]\s*|\()(?P<year>(?:19|20)\d{2})\)?\s*$").unwrap()
});
/// What providers add to channel names: "UK: ", "HD", "+1".
static CHANNEL_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z]{2,3}\s*[:|]\s*").unwrap());
static CHANNEL_QUALITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(hd|fhd|uhd|sd|4k|hevc|h265|raw|rt|backup|low latency)\b").unwrap());

#[derive(Debug, PartialEq)]
pub struct EpisodeName<'a> {
    pub show: &'a str,
    pub season: i64,
    pub episode: i64,
}

pub fn parse_episode(name: &str) -> Option<EpisodeName<'_>> {
    let found = EPISODE.captures(name)?;
    Some(EpisodeName {
        show: found.name("show")?.as_str().trim(),
        season: found["season"].parse().ok()?,
        episode: found["episode"].parse().ok()?,
    })
}

/// Splits the year off a film or show.
pub fn parse_title(name: &str) -> (String, Option<i32>) {
    match YEAR.captures(name.trim()) {
        Some(found) => (found["title"].trim().to_string(), found["year"].parse().ok()),
        None => (name.trim().to_string(), None),
    }
}

/// Makes names that mean the same thing equal: no capitals, punctuation or accents.
pub fn simplify(name: &str) -> String {
    let mut simple = String::with_capacity(name.len());
    for c in name.to_lowercase().replace('&', " and ").chars() {
        match c {
            '\'' | '’' | '.' => {}
            'à'..='å' => simple.push('a'),
            'è'..='ë' => simple.push('e'),
            'ì'..='ï' => simple.push('i'),
            'ò'..='ö' => simple.push('o'),
            'ù'..='ü' => simple.push('u'),
            'ç' => simple.push('c'),
            'ñ' => simple.push('n'),
            c if c.is_alphanumeric() => simple.push(c),
            _ if simple.ends_with(' ') || simple.is_empty() => {}
            _ => simple.push(' '),
        }
    }
    simple.trim_end().to_string()
}

/// The same for channels, also without the country and picture quality.
pub fn simplify_channel(name: &str) -> String {
    let name = CHANNEL_PREFIX.replace(name.trim(), "");
    simplify(&CHANNEL_QUALITY.replace_all(&name, " ").replace('+', " plus "))
}

/// Of names like "NZ: Sky Kids" and categories like "India | TV", as the guide writes it.
pub fn get_country(name: &str) -> Option<String> {
    let (country, _) = name.split_once([':', '|'])?;
    let country = country.trim().to_lowercase();
    let short = match country.as_str() {
        "gb" | "united kingdom" => "uk",
        "usa" | "usl" | "united states" => "us",
        "ind" | "india" => "in",
        "mex" | "mexico" | "lat" | "latino" => "mx",
        "philippines" => "ph",
        "new zealand" => "nz",
        "italy" => "it",
        "czech" => "cz",
        "peru" => "pe",
        "canada" => "ca",
        "australia" => "au",
        "spain" => "es",
        "portugal" => "pt",
        "germany" => "de",
        "france" => "fr",
        "ireland" => "ie",
        other if other.len() == 2 && other.bytes().all(|b| b.is_ascii_lowercase()) => other,
        _ => return None,
    };
    Some(short.to_string())
}

/// The same number for the same show, also after refreshing. Small enough for JavaScript.
pub fn get_show_id(show: &str) -> i64 {
    let show = show.to_lowercase();
    let hash = show
        .split_whitespace()
        .flat_map(|word| word.bytes().chain([b' ']))
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ byte as u64).wrapping_mul(0x100000001b3)
        });
    (hash >> 12) as i64
}

#[cfg(test)]
mod test_titles {
    use super::*;

    fn episode(name: &str) -> (String, i64, i64) {
        let e = parse_episode(name).unwrap();
        (e.show.to_string(), e.season, e.episode)
    }

    #[test]
    fn reads_episodes() {
        assert_eq!(episode("Alphablocks S03 E24"), ("Alphablocks".into(), 3, 24));
        assert_eq!(
            episode("Waterloo Road - S06E06 (2010)"),
            ("Waterloo Road".into(), 6, 6)
        );
        assert_eq!(
            episode("Tom and Jerry (1940) S1950 E31"),
            ("Tom and Jerry (1940)".into(), 1950, 31)
        );
        assert_eq!(parse_episode("Apollo 13 - 1995"), None);
        assert_eq!(parse_episode("S.W.A.T. - 2003"), None);
    }

    #[test]
    fn reads_countries() {
        assert_eq!(get_country("NZ: Sky Kids").as_deref(), Some("nz"));
        assert_eq!(get_country("Italy | TV (Test)").as_deref(), Some("it"));
        assert_eq!(get_country("Sports | DAZN"), None);
        assert_eq!(get_country("BBC One"), None);
    }

    #[test]
    fn reads_years() {
        assert_eq!(parse_title("Body Double - 1984"), ("Body Double".into(), Some(1984)));
        assert_eq!(parse_title("Snowpiercer (2013)"), ("Snowpiercer".into(), Some(2013)));
        assert_eq!(parse_title("Blade Runner 2049"), ("Blade Runner 2049".into(), None));
        assert_eq!(parse_title("1917 - 2019"), ("1917".into(), Some(2019)));
        assert_eq!(parse_title("2012"), ("2012".into(), None));
    }

    #[test]
    fn compares_names() {
        assert_eq!(simplify("Law & Order"), simplify("Law and Order"));
        assert_eq!(simplify("Pokémon: The Movie!"), "pokemon the movie");
        assert_eq!(simplify_channel("UK: BBC One FHD"), simplify_channel("BBC One"));
        assert_ne!(simplify_channel("ITV 1 +1"), simplify_channel("ITV 1"));
    }

    #[test]
    fn show_ids_are_stable_and_safe_in_javascript() {
        assert_eq!(get_show_id("The  Simpsons"), get_show_id("the simpsons"));
        assert_ne!(get_show_id("The Simpsons"), get_show_id("Futurama"));
        assert!(get_show_id("The Simpsons") < 1 << 53);
    }
}
