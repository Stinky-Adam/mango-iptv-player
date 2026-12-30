//! Where the intro and the credits of an episode are. Some files say so themselves, in their chapters. The rest comes from
//! IntroDB (introdb.app), a free database that viewers fill in. That only gets the IMDb number and which episode it is.

use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::{
    cache, details, embedded, log::log,
    progress::{self, Key},
    settings::get_settings,
    types::Channel,
};

const DATABASE: &str = "https://api.introdb.app/segments";
const TIMEOUT: Duration = Duration::from_secs(10);
const DAY: i64 = 24 * 60 * 60;
const KEEP_FOR: i64 = 14 * DAY;
/// Someone may add it.
const KEEP_NOTHING_FOR: i64 = DAY;
const MIN_PART: f64 = 4.0;
const MAX_PART: f64 = 6.0 * 60.0;
/// Shorter credits leave no time to press anything.
const MIN_CREDITS: f64 = 10.0;

/// In seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Part {
    start: f64,
    end: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Skips {
    intro: Option<Part>,
    recap: Option<Part>,
    /// When the credits start.
    credits: Option<f64>,
}

impl Skips {
    /// Leaves out what can't be right, for example because this version of the episode is much shorter.
    fn check(self, duration: f64) -> Self {
        let early = |x: &Part| {
            x.start >= 0.0 && (MIN_PART..=MAX_PART).contains(&(x.end - x.start)) && x.end < duration * 0.6
        };
        Self {
            intro: self.intro.filter(early),
            recap: self.recap.filter(early),
            credits: self.credits.filter(|x| *x > duration * 0.6 && *x < duration - MIN_CREDITS),
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            intro: self.intro.or(other.intro),
            recap: self.recap.or(other.recap),
            credits: self.credits.or(other.credits),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Chapter {
    #[serde(default)]
    title: Option<String>,
    time: f64,
}

/// For an episode that is playing. Whatever isn't known is left out.
pub async fn get(app: AppHandle, session: u32, channel: Channel, duration: f64) -> Result<Skips> {
    let own = read_chapters(&embedded::get_chapters(app, session).await?, duration).check(duration);
    let id = channel.id;
    embedded::set_credits(session, id, own.credits);
    if get_settings()?.skip_buttons == Some(false) {
        return Ok(Skips::default());
    }
    let Some(key) = progress::get_keys(&[channel])?.pop().flatten().filter(Key::is_episode) else {
        return Ok(own);
    };
    let found = match look_up(&key).await {
        Ok(found) => found.check(duration),
        Err(e) => {
            // The video plays just as well without.
            log(format!("Failed to look up the intro: {e:#}"));
            Skips::default()
        }
    };
    let skips = own.or(found);
    embedded::set_credits(session, id, skips.credits);
    Ok(skips)
}

/// Named by whoever made the file.
fn read_chapters(chapters: &[Chapter], duration: f64) -> Skips {
    let mut skips = Skips::default();
    for (place, chapter) in chapters.iter().enumerate() {
        let title = chapter.title.as_deref().unwrap_or_default().trim().to_lowercase();
        let end = chapters.get(place + 1).map_or(duration, |x| x.time);
        let part = Some(Part { start: chapter.time, end });
        let has = |words: &[&str]| words.iter().any(|x| title.contains(x));
        if has(&["recap", "previously"]) {
            skips.recap = skips.recap.or(part);
        } else if has(&["intro", "opening", "title sequence", "main title"]) || title == "op" {
            skips.intro = skips.intro.or(part);
        } else if has(&["credits", "outro"]) || title.starts_with("ending") || title == "ed" {
            // Not "Defending the castle".
            skips.credits = skips.credits.or(Some(chapter.time));
        }
    }
    skips
}

async fn look_up(key: &Key) -> Result<Skips> {
    // The database has no specials.
    if key.season < 1 || key.episode < 1 {
        return Ok(Skips::default());
    }
    let Some(id) = details::get_details(key.get_show()?).await?.imdb_id else {
        return Ok(Skips::default());
    };
    let name = format!("skips:{id}:{}:{}", key.season, key.episode);
    let keep_for = |x: &Skips| if *x == Skips::default() { KEEP_NOTHING_FOR } else { KEEP_FOR };
    if let Some(known) = cache::recall(&name, keep_for)? {
        return Ok(known);
    }
    let (season, episode) = (key.season.to_string(), key.episode.to_string());
    let query = [("imdb_id", id.as_str()), ("season", &season), ("episode", &episode)];
    let answer: Answer = crate::vpn::client_for(DATABASE)?
        .timeout(TIMEOUT)
        .build()?
        .get(reqwest::Url::parse_with_params(DATABASE, query)?)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let skips = Skips::from(answer);
    cache::remember(&name, &skips)?;
    Ok(skips)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    intro: Option<Segment>,
    recap: Option<Segment>,
    outro: Option<Segment>,
}

#[derive(Debug, Deserialize)]
struct Segment {
    start_ms: Option<f64>,
    end_ms: Option<f64>,
}

impl From<Answer> for Skips {
    fn from(answer: Answer) -> Self {
        let part = |x: Segment| Some(Part { start: x.start_ms.unwrap_or(0.0) / 1000.0, end: x.end_ms? / 1000.0 });
        Self {
            intro: answer.intro.and_then(part),
            recap: answer.recap.and_then(part),
            credits: answer.outro.and_then(|x| x.start_ms).map(|x| x / 1000.0),
        }
    }
}

#[cfg(test)]
mod test_skips {
    use super::*;

    #[test]
    fn reads_the_database() {
        let text = r#"{"imdb_id":"tt0903747","media_type":"tv","intro":{"start_sec":2.5,"end_sec":58,"start_ms":2500,
            "end_ms":58000,"confidence":0.92,"submission_count":14},"recap":null,"outro":{"start_ms":2640000,"end_ms":2700000},
            "post_credits":null,"no_recap":true}"#;
        let skips = Skips::from(serde_json::from_str::<Answer>(text).unwrap());
        let expected = Skips { intro: Some(Part { start: 2.5, end: 58.0 }), recap: None, credits: Some(2640.0) };
        assert_eq!(skips.clone().check(2700.0), expected);
        // A version of 40 minutes can't have its credits after that.
        assert_eq!(skips.check(2400.0).credits, None);
    }

    #[test]
    fn reads_chapters() {
        let text = r#"[{"title":"Previously on","time":0.0},{"title":"Intro","time":40.0},{"title":"Chapter 3","time":100.5},
            {"time":900.0},{"title":"End Credits","time":2600.0}]"#;
        let chapters: Vec<Chapter> = serde_json::from_str(text).unwrap();
        let skips = read_chapters(&chapters, 2700.0).check(2700.0);
        assert_eq!(skips.recap, Some(Part { start: 0.0, end: 40.0 }));
        assert_eq!(skips.intro, Some(Part { start: 40.0, end: 100.5 }));
        assert_eq!(skips.credits, Some(2600.0));
        let scene: Vec<Chapter> = serde_json::from_str(r#"[{"title":"Defending the castle","time":2000}]"#).unwrap();
        assert_eq!(read_chapters(&scene, 2700.0), Skips::default());
        // "Opening credits" are an intro.
        let opening: Vec<Chapter> = serde_json::from_str(r#"[{"title":"Opening Credits","time":5},{"title":"","time":65}]"#).unwrap();
        let skips = read_chapters(&opening, 2700.0);
        assert_eq!((skips.intro, skips.credits), (Some(Part { start: 5.0, end: 65.0 }), None));
    }
}
