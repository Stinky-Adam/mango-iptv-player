//! Which channels are the same one: providers often list a channel several times, in another quality or as a backup.

use std::{collections::HashMap, sync::LazyLock};

use anyhow::Result;
use regex::Regex;
use serde::Serialize;

use crate::{
    guide::HOME_COUNTRY,
    media_type, sql,
    titles::{get_country, simplify_channel, simplify_film},
    types::Channel,
};

/// What providers add to the name of a channel that has its own news for every part of the country.
static REGION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:england|scotland|wales|northern|ireland|ni|london|anglia|border|central|granada|meridian|tyne|tees|west|east|north|south|country|yorkshire|and|lincolnshire|midlands|thames|valley|channel|islands|network|cumbria|oxford|cambridge|leeds|hull|stv|utv|tv|\s)+$",
    )
    .unwrap()
});

/// A live channel, and the category it's in.
pub struct LiveChannel {
    pub id: i64,
    pub source_id: i64,
    pub name: String,
    pub group: Option<String>,
    /// The provider keeps what was on earlier.
    pub archive: bool,
}

#[derive(Serialize)]
pub struct Version {
    channel: Channel,
    category: Option<String>,
    /// Made for another part of the country, so not always with the same programmes.
    regional: bool,
}

/// The same for channels that are the same one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Identity {
    /// Without spaces, as one is called "ITV 1" and the other "ITV1".
    name: String,
    country: String,
}

impl Identity {
    pub fn new(name: &str, group: Option<&str>) -> Self {
        Self {
            name: simplify_channel(name).replace(' ', ""),
            country: get_country(name).or_else(|| get_country(group?)).unwrap_or_else(|| HOME_COUNTRY.to_string()),
        }
    }
}

/// The part of the country in "BBC Two Wales", when `name` is "BBC Two".
pub fn is_regional(other: &str, name: &str) -> bool {
    let (other, name) = (simplify_channel(other), simplify_channel(name));
    let Some(rest) = strip_name(&other, &name) else { return false };
    REGION.is_match(rest)
}

/// What comes after `name`, which may have its spaces in other places.
fn strip_name<'a>(other: &'a str, name: &str) -> Option<&'a str> {
    let mut wanted = name.chars().filter(|c| *c != ' ');
    let mut next = wanted.next();
    for (i, c) in other.char_indices() {
        match next {
            // Only whole words.
            None => return (c == ' ').then_some(&other[i..]),
            Some(_) if c == ' ' => {}
            Some(x) if x == c => next = wanted.next(),
            Some(_) => return None,
        }
    }
    None
}

/// The other channels that show the same. First the ones with the same name, and then the regional ones.
pub fn get(channel: &Channel) -> Result<Vec<Version>> {
    let group = channel.group_id.map(sql::get_group_name).transpose()?.flatten();
    let own = Identity::new(&channel.name, group.as_deref());
    let mut found: Vec<(bool, LiveChannel)> = Vec::new();
    for other in sql::get_live_channels()?.into_iter().filter(|x| Some(x.id) != channel.id) {
        let identity = Identity::new(&other.name, other.group.as_deref());
        if identity == own {
            found.push((false, other));
        } else if identity.country == own.country && !own.name.is_empty() && is_regional(&other.name, &channel.name) {
            found.push((true, other));
        }
    }
    found.sort_by_key(|(regional, x)| (*regional, x.id));
    let ids: Vec<i64> = found.iter().map(|(_, x)| x.id).collect();
    let mut channels: HashMap<i64, Channel> =
        sql::get_channels_by_ids(&ids)?.into_iter().filter_map(|x| Some((x.id?, x))).collect();
    let versions = found.into_iter().filter_map(|(regional, x)| {
        Some(Version { channel: channels.remove(&x.id)?, category: x.group, regional })
    });
    Ok(versions.collect())
}

/// The same film elsewhere in the playlists, perhaps in 4K.
pub fn get_of_film(film: &Channel) -> Result<Vec<Version>> {
    let own = simplify_film(&film.name);
    let same = |(id, name, kind): &(i64, String, u8)| *kind == media_type::MOVIE && Some(*id) != film.id && simplify_film(name) == own;
    let ids: Vec<i64> = sql::get_film_names()?.into_iter().filter(same).map(|x| x.0).collect();
    let version = |channel: Channel| {
        let category = channel.group_id.map(sql::get_group_name).transpose()?.flatten();
        Ok(Version { channel, category, regional: false })
    };
    sql::get_channels_by_ids(&ids)?.into_iter().map(version).collect()
}

#[cfg(test)]
mod test_versions {
    use super::*;

    #[test]
    fn knows_the_same_channel() {
        let same = |a: &str, b: &str| Identity::new(a, None) == Identity::new(b, None);
        assert!(same("Sky Sports Main Event", "UK | Sky Sports Main Event UHD (Backup)"));
        assert!(same("Sky Sports Main Event UHD (Low Latency)", "Sky Sports Main Event"));
        assert!(same("ITV 1", "ITV1 HD RT"));
        assert!(!same("TNT Sports 1", "TNT Sports 10"));
        assert!(!same("ITV 1", "ITV 1 +1"));
        assert!(!same("NZ: Sky Sports 1", "Sky Sports 1"));
        assert_ne!(Identity::new("Boomerang", Some("India | TV")), Identity::new("Boomerang", None));
    }

    #[test]
    fn knows_the_same_film() {
        let same = |a: &str, b: &str| simplify_film(a) == simplify_film(b);
        for x in ["Heat (1995)", "4K-EN - Heat (1995)", "EN| Heat 1995 [2160p HDR]", "Heat 4K - 1995", "UHD: HEAT (1995"] {
            assert!(same("Heat - 1995", x), "{x}");
        }
        assert!(!same("Heat - 1995", "Heat - 2013"));
        assert!(!same("Heat - 1995", "The Heat - 1995"));
        assert!(!same("IT - 2017", "XX - 2017"));
        assert!(same("IT - 2017", "4K: IT (2017)"));
    }

    #[test]
    fn knows_regional_channels() {
        assert!(is_regional("BBC Two HD Northern Ireland RT", "BBC Two"));
        assert!(is_regional("BBC Two HD Network (England & Scotland)", "BBC Two"));
        assert!(is_regional("ITV1 HD Meridian (South East)", "ITV 1"));
        assert!(!is_regional("ITV 1 London +1", "ITV 1"));
        assert!(!is_regional("TNT Sports 10", "TNT Sports 1"));
        assert!(!is_regional("Sky Sports News", "Sky Sports"));
        assert!(!is_regional("BBC Two", "BBC Two"));
    }
}
