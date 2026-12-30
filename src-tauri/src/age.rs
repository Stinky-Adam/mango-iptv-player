//! The age rating of a film or show: the British one, or else the American one.

use serde::{Deserialize, Serialize};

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

/// The strictest one, as some films have several versions.
pub fn choose(british: &[&str], american: &[&str]) -> Option<Age> {
    let strictest = |found: &[&str], all: &[&str], country: &str| {
        let place = found.iter().filter_map(|x| all.iter().position(|label| *label == at_home(x))).max()?;
        Some(Age { label: all[place].to_string(), country: Some(country.to_string()) })
    };
    strictest(british, &BRITISH, "UK").or_else(|| strictest(american, &AMERICAN, "US")).or_else(|| strictest(american, &AMERICAN_TV, "US"))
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
    #[test]
    fn prefers_the_british_one() {
        let label = |british: &[&str], american: &[&str]| choose(british, american).map(|x| (x.label, x.country.unwrap()));
        let expect = |label: &str, country: &str| Some((label.to_string(), country.to_string()));
        assert_eq!(label(&["", "15"], &["R"]), expect("15", "UK"));
        assert_eq!(label(&["12A"], &[]), expect("12", "UK"));
        assert_eq!(label(&["15", "18"], &[]), expect("18", "UK"));
        assert_eq!(label(&["something new"], &["PG-13"]), expect("PG-13", "US"));
        assert_eq!(label(&[], &["TV-MA"]), expect("TV-MA", "US"));
        assert_eq!(label(&[], &[]), None);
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
}
