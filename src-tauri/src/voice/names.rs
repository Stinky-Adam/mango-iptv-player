//! The names in the playlist, as somebody would say them.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::LazyLock,
};

use anyhow::Result;
use regex::Regex;

use crate::{guide, log::log, sql, titles};

/// Of names that sound like what was heard, how many are listened for again.
const MAX_ALIKE: usize = 400;
/// How much a name has to look like it, from 0 to 1.
const MIN_ALIKE: f32 = 0.5;

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&|[\p{L}\p{N}]+(?:['’][\p{L}\p{N}]+)*").unwrap());
/// What nobody says: the country in front, and the year, quality and language behind.
static BEFORE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[A-Z0-9+]{2,5}\s*[:|]\s*|^\s*[A-Z]{2}\s+-\s+").unwrap());
static BEHIND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\s*(?:[-–|:]?\s*\b(?:19|20)\d{2}|\([^)]*\)?|\[[^\]]*\]?|\b(?:u?hd|fhd|sd|4k|hevc|h265|raw|rt)\b|[-–|:]))+\s*$")
        .unwrap()
});

/// What Windows makes of a breath or a click at the start.
static BREATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:the|a|to|had|it|but|by|do|so|in|and|of|i|i'm)(?:\s+|$)").unwrap());

struct Name {
    /// As the playlist writes it.
    shown: String,
    /// Where each word is in it, and how it's said.
    words: Vec<(Range<usize>, String)>,
    /// Which of the words somebody would say.
    said: Range<usize>,
}

pub struct Names(Vec<Name>);

/// Something to listen for again.
pub struct Phrase {
    /// Separate words, without capitals. A Mac wants them as they're written.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub spoken: String,
    pub shown: String,
}

impl Names {
    /// Without the names, voice search still works, only less well.
    pub fn load(media_types: &[u8], with_guide: bool) -> Self {
        let read = || -> Result<Vec<String>> {
            let mut names = sql::get_all_names(media_types)?;
            if with_guide {
                names.extend(guide::get_titles()?);
            }
            Ok(names)
        };
        Self::new(read().unwrap_or_else(|e| {
            log(format!("{:?}", e.context("Failed to read the names for voice search")));
            Vec::new()
        }))
    }

    pub fn new(names: impl IntoIterator<Item = String>) -> Self {
        Self(names.into_iter().filter_map(Name::read).collect())
    }

    /// The same words, the way the playlist writes them: "Spiderman" becomes "Spider-Man", and "TNT Sports one" "TNT Sports 1".
    pub fn find(&self, heard: &str) -> Option<String> {
        let found = self.look_for(heard);
        if found.as_ref().is_some_and(|x| x.0) {
            return found.map(|x| x.1);
        }
        // Windows often hears a little word in the breath before a name.
        let without = BREATH.replace(heard, "");
        let whole = Some(without).filter(|x| x != heard).and_then(|x| self.look_for(&x)).filter(|x| x.0);
        whole.or(found).map(|x| x.1)
    }

    /// Also tells whether it's a whole name.
    fn look_for(&self, heard: &str) -> Option<(bool, String)> {
        let heard = join(heard);
        if heard.is_empty() {
            return None;
        }
        // Whole names first, then the beginning of one, then anywhere. In each, the way most names write it.
        let mut found: HashMap<String, ([usize; 3], &str, usize)> = HashMap::new();
        for name in &self.0 {
            let Some(range) = name.find(&heard) else {
                continue;
            };
            let place = match (range.start <= name.said.start, range.end >= name.said.end) {
                (true, true) => 0,
                (true, false) => 1,
                _ => 2,
            };
            let shown = name.get_shown(range);
            let same = found.entry(shown.to_lowercase()).or_insert(([0; 3], shown, place));
            same.0[place] += 1;
            if place < same.2 {
                (same.1, same.2) = (shown, place);
            }
        }
        found
            .into_values()
            .max_by_key(|(places, shown, _)| (*places, std::cmp::Reverse(*shown)))
            .map(|(_, shown, best)| (best == 0, shown.to_string()))
    }

    /// Names that look the most like one of these.
    pub fn find_alike(&self, heard: &[String]) -> Vec<Phrase> {
        let heard: Vec<Vec<String>> =
            heard.iter().map(|x| split(x).into_iter().map(|(_, x)| x).collect()).filter(|x: &Vec<String>| !x.is_empty()).collect();
        let mut alike = Alike::default();
        let mut found: Vec<(f32, &Name, Range<usize>)> = Vec::new();
        // Windows also hears one word as two: "the lads iris effect" is "The Lazarus Effect".
        let letters = heard.first().map(|x| x.concat().replace(' ', "")).unwrap_or_default();
        for name in &self.0 {
            let best = heard.iter().map(|x| name.compare(x, &mut alike)).max_by(|a, b| a.0.total_cmp(&b.0));
            let best = [best, name.compare_letters(&letters)].into_iter().flatten().max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((score, range)) = best.filter(|x| x.0 >= MIN_ALIKE) {
                found.push((score, name, range));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut known = HashSet::new();
        let mut phrases = Vec::new();
        for (_, name, range) in found {
            // Both the whole name and only the part that somebody may have said.
            for range in [name.said.clone(), range] {
                let spoken = name.words[range.clone()].iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(" ");
                if known.insert(spoken.clone()) {
                    phrases.push(Phrase { spoken, shown: name.get_shown(range).to_string() });
                }
            }
            if phrases.len() >= MAX_ALIKE {
                break;
            }
        }
        phrases
    }
}

impl Name {
    fn read(shown: String) -> Option<Self> {
        let words = split(&shown);
        let start = BEFORE.find(&shown).map_or(0, |x| x.end());
        let end = BEHIND.find(&shown).map_or(shown.len(), |x| x.start());
        let first = words.iter().position(|x| x.0.start >= start)?;
        // A name can also be only a year, like "1917".
        let last = words.iter().rposition(|x| x.0.end <= end).filter(|x| *x >= first);
        let said = last.map_or(first..first + 1, |x| first..x + 1);
        Some(Self { shown, words, said })
    }

    fn get_shown(&self, words: Range<usize>) -> &str {
        &self.shown[self.words[words.start].0.start..self.words[words.end - 1].0.end]
    }

    /// Whole words with the same letters. The spaces between them don't matter.
    fn find(&self, heard: &str) -> Option<Range<usize>> {
        (0..self.words.len()).find_map(|start| {
            let mut left = heard;
            for (i, (_, word)) in self.words.iter().enumerate().skip(start) {
                for part in word.split(' ') {
                    left = left.strip_prefix(part)?;
                }
                if left.is_empty() {
                    return Some(start..i + 1);
                }
            }
            None
        })
    }

    /// Of the whole name, without looking at where the words begin and end.
    fn compare_letters(&self, heard: &str) -> Option<(f32, Range<usize>)> {
        let count = |x: &str| x.chars().count();
        let length: usize = self.words[self.said.clone()].iter().map(|x| count(&x.1)).sum();
        // Too short or too long to look alike anyway, which is most of them.
        if length.abs_diff(count(heard)) * 3 > length {
            return None;
        }
        let whole: String = self.words[self.said.clone()].iter().map(|x| x.1.replace(' ', "")).collect();
        Some((compare_words(&whole, heard), self.said.clone()))
    }

    /// The part that looks the most like it, and how much.
    fn compare(&self, heard: &[String], alike: &mut Alike) -> (f32, Range<usize>) {
        let count = heard.len().min(self.said.len());
        let mut best = (0.0, self.said.clone());
        for start in self.said.start..=self.said.end - count {
            let part = &self.words[start..start + count];
            let same: f32 = part.iter().zip(heard).map(|(a, b)| alike.get(&a.1, b)).sum();
            let score = same / heard.len().max(count) as f32;
            if score > best.0 {
                best = (score, start..start + count);
            }
        }
        // Somebody rather says the whole name than a part.
        best.0 -= 0.02 * (self.said.len() - count).min(5) as f32;
        best
    }
}

/// Remembers which words look alike, as the same ones come back in thousands of names.
#[derive(Default)]
struct Alike(HashMap<String, HashMap<String, f32>>);

impl Alike {
    fn get(&mut self, name: &str, heard: &str) -> f32 {
        if !self.0.contains_key(heard) {
            self.0.insert(heard.to_string(), HashMap::new());
        }
        let known = self.0.get_mut(heard).unwrap();
        if let Some(x) = known.get(name) {
            return *x;
        }
        let x = compare_words(name, heard);
        known.insert(name.to_string(), x);
        x
    }
}

/// From 0 to 1: how many letters are the same, in the same order.
fn compare_words(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (before + usize::from(x != y)).min(above + 1).min(row[j] + 1);
            before = above;
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
}

/// Only one of those little words so far, which is not worth showing.
pub fn is_breath(heard: &str) -> bool {
    BREATH.replace(heard, "").is_empty()
}

/// Whether most of what was heard is still in it.
pub fn is_as_long(name: &str, heard: &str) -> bool {
    join(name).chars().count() as f32 >= 0.7 * join(heard).chars().count() as f32
}

fn join(text: &str) -> String {
    split(text).into_iter().map(|x| x.1.replace(' ', "")).collect()
}

fn split(text: &str) -> Vec<(Range<usize>, String)> {
    WORD.find_iter(text).map(|x| (x.range(), say(x.as_str()))).filter(|x| !x.1.is_empty()).collect()
}

/// How a word is said, in plain letters. That is more than one word for most numbers.
fn say(word: &str) -> String {
    let word = titles::simplify(word);
    match word.as_str() {
        "dr" => "doctor".to_string(),
        "mr" => "mister".to_string(),
        "st" => "saint".to_string(),
        "vs" | "v" => "versus".to_string(),
        _ => match word.parse::<u32>() {
            Ok(number) if word.len() <= 4 => say_number(number),
            _ => word,
        },
    }
}

fn say_number(number: u32) -> String {
    const SMALL: [&str; 20] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
        "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let (large, small) = (number / 100, number % 100);
    match number {
        0..20 => SMALL[number as usize].to_string(),
        20..100 if number % 10 == 0 => TENS[number as usize / 10 - 2].to_string(),
        20..100 => format!("{} {}", TENS[number as usize / 10 - 2], SMALL[number as usize % 10]),
        1000..=9999 if number % 1000 == 0 => format!("{} thousand", SMALL[number as usize / 1000]),
        1000..=9999 if (number / 10) % 100 == 0 => format!("{} thousand and {}", SMALL[number as usize / 1000], say_number(small)),
        _ if small == 0 => format!("{} hundred", say_number(large)),
        // Like years.
        1000..=9999 if small < 10 => format!("{} oh {}", say_number(large), say_number(small)),
        1000..=9999 => format!("{} {}", say_number(large), say_number(small)),
        _ => format!("{} hundred and {}", say_number(large), say_number(small)),
    }
}

#[cfg(test)]
mod test_names {
    use super::*;

    fn names() -> Names {
        Names::new(
            [
                "UK: TNT Sports 1 UHD", "UK: Sky Sports Main Event FHD", "Spider-Man: No Way Home (2021)", "Spider-Man (2002)",
                "Peep Show", "1917 (2019)", "1917", "Dr. No - 1962", "Doctor Who", "Doctor Who (2005)", "Schindler's List (1993)",
                "Fast & Furious", "The Lazarus Effect", "The Office (US)", "BBC One London", "UK: BBC One HD", "Amélie", "24", "Blade Runner 2049 - 2017", "...",
            ]
            .map(String::from),
        )
    }

    #[test]
    fn writes_it_like_the_playlist() {
        for (heard, shown) in [
            ("TNT sports one", "TNT Sports 1"),
            ("sky sports main event", "Sky Sports Main Event"),
            ("main event", "Main Event"),
            ("Spiderman", "Spider-Man"),
            ("spider man no way home", "Spider-Man: No Way Home"),
            ("Dr. Who", "Doctor Who"),
            ("the doctor who", "Doctor Who"),
            ("doctor no", "Dr. No"),
            ("Schindler's list", "Schindler's List"),
            ("fast and furious", "Fast & Furious"),
            ("BBC 1", "BBC One"),
            ("amelie", "Amélie"),
            ("nineteen seventeen", "1917"),
            ("twenty four", "24"),
            ("blade runner twenty forty nine", "Blade Runner 2049"),
        ] {
            assert_eq!(names().find(heard).as_deref(), Some(shown), "{heard}");
        }
    }

    #[test]
    fn leaves_other_things_alone() {
        for heard in ["", "...", "tom hanks", "peep", "sports 11", "who is it"] {
            let found = names().find(heard);
            assert!(found.is_none() || heard == "peep", "{heard}: {found:?}");
        }
    }

    #[test]
    fn finds_what_sounds_alike() {
        let first = |heard: &str| names().find_alike(&[heard.to_string()]).first().map(|x| (x.spoken.clone(), x.shown.clone()));
        assert_eq!(first("keep show"), Some(("peep show".to_string(), "Peep Show".to_string())));
        assert_eq!(first("tnt sport one"), Some(("tnt sports one".to_string(), "TNT Sports 1".to_string())));
        assert_eq!(first("the lads iris effect"), Some(("the lazarus effect".to_string(), "The Lazarus Effect".to_string())));
        assert_eq!(first("something else entirely"), None);
        assert!(names().find_alike(&[]).is_empty());
    }

    #[test]
    fn keeps_what_was_heard() {
        assert!(is_as_long("Peep Show", "keep shall"));
        assert!(!is_as_long("Margaux", "Margo Robbie"));
        assert!(is_breath("the") && is_breath("I'm") && !is_breath("the net") && !is_breath("BBC"));
    }

    #[test]
    fn says_numbers() {
        for (number, spoken) in [
            (7, "seven"), (20, "twenty"), (42, "forty two"), (100, "one hundred"), (101, "one hundred and one"),
            (1917, "nineteen seventeen"), (1900, "nineteen hundred"), (2000, "two thousand"), (2001, "two thousand and one"),
            (2049, "twenty forty nine"), (1408, "fourteen oh eight"),
        ] {
            assert_eq!(say_number(number), spoken);
        }
    }
}
