//! The Football Centre: football fixtures, scores, tables and line-ups from ESPN's website, and which of the user's channels show a match.
//! ESPN gives these without a key, but doesn't promise that it always will. So what was fetched is kept, and shown when it can't be
//! reached. Nothing about the user is sent there.

mod channels;
mod espn;

use std::{collections::HashMap, time::Duration};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Datelike, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{sync::Mutex, task::JoinSet};

use crate::{cache, log::log};
pub use channels::Found;
pub use espn::{Details, Leader, Match, Table};

const SITE: &str = "https://site.api.espn.com/apis/site/v2/sports/soccer";
const TABLES: &str = "https://site.api.espn.com/apis/v2/sports/soccer";
const TIMEOUT: Duration = Duration::from_secs(20);
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// How much is shown, before and after now.
const PAST: i64 = 14 * DAY;
const FUTURE: i64 = 35 * DAY;
/// National teams sometimes don't play for four months.
const FUTURE_INTERNATIONAL: i64 = 135 * DAY;
/// How often everything is fetched again. Matches move to another day for television.
const KEEP_MATCHES: i64 = 3 * HOUR;
/// The same for the scores, while a match is played.
const KEEP_SCORES: i64 = 40;
const KEEP_TABLE: i64 = 10 * MINUTE;
const KEEP_LEADERS: i64 = 6 * HOUR;
/// After this it's over, also when nobody said so.
const LONGEST_MATCH: i64 = 4 * HOUR;
/// Of a failed attempt, before the next one.
const TRY_AGAIN_AFTER: i64 = MINUTE;

pub struct Competition {
    id: &'static str,
    name: &'static str,
    /// Empty when it's of several.
    country: &'static str,
    /// Where it's listed.
    area: &'static str,
    /// ESPN's number of its logo.
    logo: u32,
    /// Cups have none.
    table: bool,
    /// Shown until the user chooses otherwise.
    at_first: bool,
}

const BRITAIN: &str = "England and Scotland";
const EUROPE_CUPS: &str = "European cups";
const INTERNATIONAL: &str = "International";
const EUROPE: &str = "Rest of Europe";
const WORLD: &str = "Rest of the world";

/// In the order in which the page shows them.
#[rustfmt::skip]
const COMPETITIONS: [Competition; 30] = [
    Competition { id: "eng.1", name: "Premier League", country: "England", area: BRITAIN, logo: 23, table: true, at_first: true },
    Competition { id: "uefa.champions", name: "Champions League", country: "", area: EUROPE_CUPS, logo: 2, table: true, at_first: true },
    Competition { id: "uefa.europa", name: "Europa League", country: "", area: EUROPE_CUPS, logo: 2310, table: true, at_first: true },
    Competition { id: "uefa.europa.conf", name: "Conference League", country: "", area: EUROPE_CUPS, logo: 20296, table: true, at_first: true },
    Competition { id: "eng.fa", name: "FA Cup", country: "England", area: BRITAIN, logo: 40, table: false, at_first: true },
    Competition { id: "eng.league_cup", name: "Carabao Cup", country: "England", area: BRITAIN, logo: 41, table: false, at_first: true },
    Competition { id: "eng.2", name: "Championship", country: "England", area: BRITAIN, logo: 24, table: true, at_first: true },
    Competition { id: "sco.1", name: "Scottish Premiership", country: "Scotland", area: BRITAIN, logo: 45, table: true, at_first: false },
    Competition { id: "fifa.world", name: "World Cup", country: "", area: INTERNATIONAL, logo: 4, table: true, at_first: true },
    Competition { id: "uefa.euro", name: "Euros", country: "", area: INTERNATIONAL, logo: 74, table: true, at_first: true },
    Competition { id: "uefa.nations", name: "Nations League", country: "Europe", area: INTERNATIONAL, logo: 2395, table: true, at_first: true },
    Competition { id: "fifa.worldq.uefa", name: "World Cup qualifiers", country: "Europe", area: INTERNATIONAL, logo: 67, table: true, at_first: true },
    Competition { id: "uefa.euroq", name: "Euro qualifiers", country: "Europe", area: INTERNATIONAL, logo: 56, table: true, at_first: true },
    Competition { id: "fifa.friendly", name: "International friendlies", country: "", area: INTERNATIONAL, logo: 53, table: false, at_first: true },
    Competition { id: "conmebol.america", name: "Copa América", country: "South America", area: INTERNATIONAL, logo: 83, table: true, at_first: false },
    Competition { id: "caf.nations", name: "Africa Cup of Nations", country: "Africa", area: INTERNATIONAL, logo: 76, table: true, at_first: false },
    Competition { id: "afc.asian.cup", name: "Asian Cup", country: "Asia", area: INTERNATIONAL, logo: 2243, table: true, at_first: false },
    Competition { id: "concacaf.gold", name: "Gold Cup", country: "North America", area: INTERNATIONAL, logo: 59, table: true, at_first: false },
    Competition { id: "esp.1", name: "La Liga", country: "Spain", area: EUROPE, logo: 15, table: true, at_first: true },
    Competition { id: "ger.1", name: "Bundesliga", country: "Germany", area: EUROPE, logo: 10, table: true, at_first: true },
    Competition { id: "ita.1", name: "Serie A", country: "Italy", area: EUROPE, logo: 12, table: true, at_first: true },
    Competition { id: "fra.1", name: "Ligue 1", country: "France", area: EUROPE, logo: 9, table: true, at_first: true },
    Competition { id: "ned.1", name: "Eredivisie", country: "Netherlands", area: EUROPE, logo: 11, table: true, at_first: false },
    Competition { id: "por.1", name: "Primeira Liga", country: "Portugal", area: EUROPE, logo: 14, table: true, at_first: false },
    Competition { id: "tur.1", name: "Süper Lig", country: "Turkey", area: EUROPE, logo: 18, table: true, at_first: false },
    Competition { id: "usa.1", name: "MLS", country: "USA and Canada", area: WORLD, logo: 19, table: true, at_first: false },
    Competition { id: "mex.1", name: "Liga MX", country: "Mexico", area: WORLD, logo: 22, table: true, at_first: false },
    Competition { id: "bra.1", name: "Brasileirão", country: "Brazil", area: WORLD, logo: 85, table: true, at_first: false },
    Competition { id: "arg.1", name: "Liga Profesional", country: "Argentina", area: WORLD, logo: 1, table: true, at_first: false },
    Competition { id: "ksa.1", name: "Saudi Pro League", country: "Saudi Arabia", area: WORLD, logo: 2488, table: true, at_first: false },
];

impl Competition {
    /// How far ahead its matches are shown.
    fn get_future(&self) -> i64 {
        if self.area == INTERNATIONAL { FUTURE_INTERNATIONAL } else { FUTURE }
    }

    /// `choices` has the ones that were turned off, and with a plus those that were turned on. The others are as they were at first, so new
    /// ones can be added later.
    fn is_shown(&self, choices: &str) -> bool {
        let mut choices = choices.split(',');
        choices.find_map(|x| if x == self.id { Some(false) } else { (x.strip_prefix('+')? == self.id).then_some(true) }).unwrap_or(self.at_first)
    }
}

/// What is known of one competition.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Known {
    matches: Vec<Match>,
    /// When everything was fetched, and when the scores were.
    fetched: i64,
    scored: i64,
    /// When that failed.
    failed: i64,
}

#[derive(Debug, Serialize)]
pub struct CompetitionInfo {
    id: &'static str,
    name: &'static str,
    country: &'static str,
    area: &'static str,
    logo: String,
    table: bool,
    shown: bool,
}

#[derive(Debug, Serialize)]
pub struct Sports {
    /// Also those that aren't shown.
    competitions: Vec<CompetitionInfo>,
    /// Of those that are, by time.
    matches: Vec<Match>,
    /// Of the oldest part.
    updated: i64,
    /// Something couldn't be fetched, so it may be old.
    outdated: bool,
}

/// So the page and the button on Home don't both fetch it.
static FETCHING: Mutex<()> = Mutex::const_new(());

/// Around the VPN on purpose, as the owner allowed: ESPN refuses the addresses of VPNs. It's only told which competition or match is asked for.
fn get_client() -> Result<Client> {
    Ok(Client::builder().timeout(TIMEOUT).build()?)
}

fn find_competition(id: &str) -> Result<&'static Competition> {
    COMPETITIONS.iter().find(|x| x.id == id).context("no such competition")
}

fn get_key(competition: &str) -> String {
    format!("sports:1:{competition}")
}

fn recall_known(competition: &str) -> Known {
    cache::recall(&get_key(competition), |_: &Known| i64::MAX).ok().flatten().unwrap_or_default()
}

/// The matches around now, with the latest scores. `again` fetches everything, also when it's recent. Only what is shown is fetched.
pub async fn get(again: bool, choices: &str) -> Result<Sports> {
    let _fetching = FETCHING.lock().await;
    let client = get_client()?;
    let now = Utc::now().timestamp();
    let mut tasks = JoinSet::new();
    for (place, competition) in COMPETITIONS.iter().enumerate().filter(|(_, x)| x.is_shown(choices)) {
        let client = client.clone();
        tasks.spawn(async move { (place, renew(&client, competition, now, again).await) });
    }
    let mut all: Vec<(usize, Known)> = tasks.join_all().await;
    all.sort_by_key(|(place, _)| *place);
    if !all.is_empty() && all.iter().all(|(_, x)| x.fetched == 0) {
        bail!("The matches can't be reached right now");
    }
    let mut matches: Vec<(i64, usize, Match)> = Vec::new();
    let mut updated = now;
    let mut outdated = false;
    for (place, known) in all {
        outdated |= known.failed > known.fetched.max(known.scored);
        if known.fetched > 0 {
            updated = updated.min(known.fetched.max(known.scored));
        }
        matches.extend(known.matches.into_iter().map(|x| (x.start, place, x)));
    }
    matches.sort_by_key(|(start, place, _)| (*start, *place));
    let competitions = COMPETITIONS.iter().map(|x| CompetitionInfo {
        id: x.id,
        name: x.name,
        country: x.country,
        area: x.area,
        logo: format!("https://a.espncdn.com/i/leaguelogos/soccer/500/{}.png", x.logo),
        table: x.table,
        shown: x.is_shown(choices),
    });
    Ok(Sports { competitions: competitions.collect(), matches: matches.into_iter().map(|(.., x)| x).collect(), updated, outdated })
}

/// Fetches what is too old. When that fails, what there was stays.
async fn renew(client: &Client, competition: &Competition, now: i64, again: bool) -> Known {
    let id = competition.id;
    let mut known = recall_known(id);
    if !again && now - known.failed < TRY_AGAIN_AFTER {
        return known;
    }
    let result = if again || now - known.fetched >= KEEP_MATCHES {
        fetch_matches(client, competition, now).await.map(|matches| {
            known = Known { matches, fetched: now, scored: now, failed: 0 };
        })
    } else if now - known.scored >= KEEP_SCORES && known.matches.iter().any(|x| is_due(x, now)) {
        fetch_scores(client, id, &mut known.matches, now).await.map(|_| known.scored = now)
    } else {
        return known;
    };
    if let Err(e) = result {
        log(format!("No new matches of {id}: {e:#}"));
        known.failed = now;
    }
    if let Err(e) = cache::remember(&get_key(id), &known) {
        log(format!("The matches of {id} can't be kept: {e:#}"));
    }
    known
}

/// Whether its score can change now.
fn is_due(x: &Match, now: i64) -> bool {
    !x.is_over() && x.start <= now + 5 * MINUTE && now < x.start + LONGEST_MATCH
}

async fn fetch_matches(client: &Client, competition: &Competition, now: i64) -> Result<Vec<Match>> {
    let id = competition.id;
    let last = now + competition.get_future();
    let mut found: HashMap<String, Match> = HashMap::new();
    // Only whole months or single days work: asking for a longer time gives an error.
    for month in get_months(now - PAST, last) {
        let page = fetch(client, &format!("{SITE}/{id}/scoreboard?limit=500&dates={month}")).await?;
        found.extend(espn::read_matches(&page, id)?.into_iter().map(|x| (x.id.clone(), x)));
    }
    Ok(found.into_values().filter(|x| x.start > now - PAST && x.start < last).collect())
}

async fn fetch_scores(client: &Client, competition: &str, matches: &mut [Match], now: i64) -> Result<()> {
    let mut days: Vec<String> = matches.iter().filter(|x| is_due(x, now)).filter_map(|x| get_day(x.start)).collect();
    days.sort();
    days.dedup();
    for day in days {
        let page = fetch(client, &format!("{SITE}/{competition}/scoreboard?limit=500&dates={day}")).await?;
        for new in espn::read_matches(&page, competition)? {
            if let Some(old) = matches.iter_mut().find(|x| x.id == new.id) {
                *old = new;
            }
        }
    }
    Ok(())
}

/// ESPN's days are those of New York. Hardly any match starts around midnight there, and those get their score with the next full fetch.
fn get_day(time: i64) -> Option<String> {
    Some(DateTime::from_timestamp(time - 5 * HOUR, 0)?.format("%Y%m%d").to_string())
}

/// Such as 202612 and 202701.
fn get_months(from: i64, to: i64) -> Vec<String> {
    let get = |x: i64| DateTime::from_timestamp(x, 0).map(|x| (x.year(), x.month())).unwrap_or_default();
    let ((mut year, mut month), last) = (get(from), get(to));
    let mut months = Vec::new();
    while (year, month) <= last {
        months.push(format!("{year}{month:02}"));
        (year, month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    }
    months
}

async fn fetch(client: &Client, url: &str) -> Result<Value> {
    Ok(client.get(url).send().await?.error_for_status()?.json().await?)
}

/// What was kept, unless it's too old. Then it's fetched, and the old one is only used when that fails.
async fn get_kept<T: Serialize + serde::de::DeserializeOwned>(
    key: &str,
    keep_for: i64,
    url: &str,
    read: impl Fn(&Value) -> T,
) -> Result<T> {
    if let Some(known) = cache::recall(key, |_: &T| keep_for)? {
        return Ok(known);
    }
    let client = get_client()?;
    match fetch(&client, url).await {
        Ok(page) => {
            let value = read(&page);
            cache::remember(key, &value)?;
            Ok(value)
        }
        Err(e) => cache::recall(key, |_: &T| i64::MAX)?.ok_or(e),
    }
}

pub async fn get_tables(competition: &str) -> Result<Vec<Table>> {
    let id = find_competition(competition)?.id;
    get_kept(&format!("sports-table:1:{id}"), KEEP_TABLE, &format!("{TABLES}/{id}/standings"), espn::read_tables).await
}

/// Who made the most goals, and who gave the most passes for one.
pub async fn get_leaders(competition: &str) -> Result<Vec<Leader>> {
    let id = find_competition(competition)?.id;
    get_kept(&format!("sports-leaders:1:{id}"), KEEP_LEADERS, &format!("{SITE}/{id}/statistics"), espn::read_leaders).await
}

/// Everything about one match.
pub async fn get_details(competition: &str, id: &str) -> Result<Details> {
    let competition = find_competition(competition)?.id;
    if id.is_empty() || !id.bytes().all(|x| x.is_ascii_digit()) {
        bail!("no such match");
    }
    let is_over = recall_known(competition).matches.iter().any(|x| x.id == id && x.is_over());
    let keep_for = if is_over { 12 * HOUR } else { KEEP_SCORES };
    // So a match that just ended isn't shown as it was a moment before.
    let key = format!("sports-match:1:{id}:{is_over}");
    get_kept(&key, keep_for, &format!("{SITE}/{competition}/summary?event={id}"), espn::read_details).await
}

/// The channels for each match, by its id, as far as the TV guide goes.
pub fn get_channels(choices: &str) -> Result<Found> {
    let since = Utc::now().timestamp() - 7 * DAY;
    let matches: Vec<Match> =
        COMPETITIONS.iter().filter(|x| x.is_shown(choices)).flat_map(|x| recall_known(x.id).matches).filter(|x| x.start > since).collect();
    channels::find(&matches)
}

#[cfg(test)]
mod test_sports {
    use super::*;

    #[test]
    fn asks_for_every_month() {
        let time = |x: &str| DateTime::parse_from_rfc3339(x).unwrap().timestamp();
        let months = get_months(time("2026-12-15T00:00:00Z"), time("2027-02-02T00:00:00Z"));
        assert_eq!(months, ["202612", "202701", "202702"]);
        assert_eq!(get_months(0, 0), ["197001"]);
        assert_eq!(get_day(time("2026-12-29T22:00:00Z")).unwrap(), "20261229");
    }

    #[test]
    fn shows_what_was_chosen() {
        let shown = |choices: &str| -> Vec<&str> { COMPETITIONS.iter().filter(|x| x.is_shown(choices)).map(|x| x.id).collect() };
        assert!(shown("").contains(&"eng.1") && shown("").contains(&"esp.1") && !shown("").contains(&"sco.1"));
        let chosen = shown("eng.2,+sco.1,uefa.europa.conf");
        assert!(chosen.contains(&"sco.1") && chosen.contains(&"uefa.europa") && !chosen.contains(&"eng.2") && !chosen.contains(&"uefa.europa.conf"));
    }

    /// With the real feed, `cargo test real_feed -- --ignored --nocapture`. With `MANGOIPTV_TEST_DATA` it also
    /// fills that test copy.
    #[tokio::test]
    #[ignore]
    async fn real_feed() {
        let client = get_client().unwrap();
        let now = Utc::now().timestamp();
        let fills = std::env::var("MANGOIPTV_TEST_DATA").is_ok();
        for x in COMPETITIONS {
            let matches = fetch_matches(&client, &x, now).await.unwrap();
            if fills {
                let known = Known { matches: matches.clone(), fetched: now, scored: now, ..Default::default() };
                cache::remember(&get_key(x.id), &known).unwrap();
                if x.table {
                    let page = fetch(&client, &format!("{TABLES}/{}/standings", x.id)).await.unwrap();
                    cache::remember(&format!("sports-table:1:{}", x.id), &espn::read_tables(&page)).unwrap();
                    let page = fetch(&client, &format!("{SITE}/{}/statistics", x.id)).await.unwrap();
                    cache::remember(&format!("sports-leaders:1:{}", x.id), &espn::read_leaders(&page)).unwrap();
                }
                let near = matches.iter().filter(|x| (x.start - now).abs() < 2 * DAY).take(12);
                for one in near {
                    let page = fetch(&client, &format!("{SITE}/{}/summary?event={}", x.id, one.id)).await.unwrap();
                    cache::remember(&format!("sports-match:1:{}:{}", one.id, one.is_over()), &espn::read_details(&page)).unwrap();
                }
            }
            println!("{}: {} matches", x.name, matches.len());
            if let Some(one) = matches.iter().filter(|x| x.is_over()).max_by_key(|x| x.start) {
                println!("  {one:?}");
                let page = fetch(&client, &format!("{SITE}/{}/summary?event={}", x.id, one.id)).await.unwrap();
                println!("  {:?}", espn::read_details(&page));
            }
            if x.table {
                let tables = espn::read_tables(&fetch(&client, &format!("{TABLES}/{}/standings", x.id)).await.unwrap());
                println!("  tables {:?}", tables.iter().map(|x| (&x.name, x.rows.len())).collect::<Vec<_>>());
            }
        }
    }
}
