//! Which channels show a match. The TV guide says so, by the names of both teams at the time it starts. Some providers also have channels
//! that are named after the match they show.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use anyhow::Result;
use chrono::{DateTime, Datelike, NaiveDate};
use regex::Regex;
use serde::Serialize;

use super::espn::{Match, Team};
use crate::{
    guide::{self, HOME_COUNTRY, Programme},
    sql,
    titles::simplify,
    types::Channel,
    versions::is_regional,
};

const MINUTE: i64 = 60;
/// A broadcast starts up to this long before the match, or a little after it.
const EARLY: i64 = 105 * MINUTE;
const LATE: i64 = 10 * MINUTE;
/// And goes on at least this long after the start of the match. Shorter is a summary.
const LEAST: i64 = 85 * MINUTE;
/// How close together both teams have to be in a description. Further apart, it's often about several matches.
const TOGETHER: usize = 60;

/// Not the match itself, or not of these teams.
static OTHER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)highlight|classic|archive|replay|\brepeat|\brerun|mini.?match|review|preview|relive|look back|shortcut|goals show|\bu-?(1\d|2[0-3])s?\b|under.?(1\d|2[0-3])\b|premier league 2\b|women|\bwsl\b|ladies|youth|rugby|cricket|basketball|\bnba\b|netball|hockey|futsal|darts|e-?football|esport|resumen|mejores momentos|zusammenfassung|wiederholung|repetici|frauen|femeni|juvenil|primavera|\bsub.?(1\d|2[0-3])\b",
    )
    .unwrap()
});
/// Without the picture.
static COMMENTARY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)talksport|(radio|audio|live) commentary|matchday live|match ?day live").unwrap());
static FOOTBALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)football|soccer|league|premiership|championship|\bcup\b|\bepl\b|\befl\b|\buefa\b|copa|liga|serie a\b|ligue 1|eredivisie|\bmls\b|s[uü]per lig|brasileir").unwrap()
});
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:19|20)\d\d\b").unwrap());
/// Such as 29/12, 29 Dec, Dec 29 and 2026-12-29.
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:20\d\d-(?P<m1>\d\d)-(?P<d1>\d\d)|(?P<d2>\d{1,2})/(?P<m2>\d{1,2})",
        r"|(?P<d3>\d{1,2})(?:st|nd|rd|th)? (?P<m3>jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*",
        r"|(?P<m4>jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]* (?P<d4>\d{1,2}))\b"
    ))
    .unwrap()
});
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// What else a team is called, by its simplified name.
const ALSO: [(&str, &[&str]); 78] = [
    ("manchester united", &["man united", "man utd", "manchester utd", "man u"]),
    ("manchester city", &["man city"]),
    ("tottenham hotspur", &["tottenham", "spurs"]),
    ("wolverhampton wanderers", &["wolves", "wolverhampton"]),
    ("nottingham forest", &["nottm forest", "notts forest"]),
    ("west ham united", &["west ham"]),
    ("west bromwich albion", &["west brom", "wba"]),
    ("queens park rangers", &["qpr"]),
    ("sheffield united", &["sheffield utd", "sheff utd"]),
    ("sheffield wednesday", &["sheff wed"]),
    ("milton keynes dons", &["mk dons"]),
    ("dundee united", &["dundee utd"]),
    ("heart of midlothian", &["hearts"]),
    ("paris saint germain", &["psg", "paris sg", "paris st germain"]),
    ("internazionale", &["inter", "inter milan"]),
    ("ac milan", &["milan"]),
    ("as roma", &["roma"]),
    ("fc porto", &["porto"]),
    ("bayern munich", &["bayern"]),
    ("atletico madrid", &["atletico", "atl madrid"]),
    ("athletic club", &["athletic bilbao", "athletic"]),
    ("sporting cp", &["sporting lisbon", "sporting"]),
    ("psv eindhoven", &["psv"]),
    ("olympiacos", &["olympiakos"]),
    ("union st gilloise", &["union saint gilloise", "union sg", "union st gilloise"]),
    ("slavia prague", &["slavia praha"]),
    ("sparta prague", &["sparta praha"]),
    ("nec nijmegen", &["nec"]),
    ("az alkmaar", &["az"]),
    ("hapoel beer", &["hapoel beer sheva", "beer sheva"]),
    ("ofi crete", &["ofi"]),
    ("barcelona", &["barca"]),
    ("deportivo", &["deportivo la coruna", "dep la coruna"]),
    ("racing santander", &["racing de santander"]),
    ("borussia dortmund", &["bvb"]),
    ("borussia monchengladbach", &["m gladbach", "mgladbach"]),
    ("fc cologne", &["koln", "1 fc koln"]),
    ("hamburg sv", &["hamburger sv", "hsv"]),
    ("schalke 04", &["schalke"]),
    ("lyon", &["olympique lyonnais"]),
    ("strasbourg", &["rc strasbourg"]),
    ("ajax amsterdam", &["ajax"]),
    ("vitoria de guimaraes", &["vitoria guimaraes", "vitoria sc"]),
    ("istanbul basaksehir", &["basaksehir"]),
    ("new york city fc", &["new york city", "nycfc"]),
    ("red bull new york", &["new york red bulls", "ny red bulls"]),
    ("lafc", &["los angeles fc"]),
    ("la galaxy", &["los angeles galaxy"]),
    ("guadalajara", &["chivas"]),
    ("pumas unam", &["pumas"]),
    ("america", &["club america"]),
    ("athletico pr", &["athletico paranaense"]),
    ("atletico mg", &["atletico mineiro"]),
    ("vasco da gama", &["vasco"]),
    ("red bull bragantino", &["bragantino"]),
    ("atletico tucuman", &["atl tucuman"]),
    ("velez sarsfield", &["velez"]),
    // National teams
    ("england", &["inglaterra", "angleterre", "inghilterra"]),
    ("scotland", &["schottland", "escocia", "ecosse"]),
    ("republic of ireland", &["ireland", "rep of ireland", "roi"]),
    ("northern ireland", &["n ireland"]),
    ("germany", &["deutschland", "alemania", "allemagne", "germania"]),
    ("spain", &["espana", "spanien", "espagne", "spagna"]),
    ("france", &["frankreich", "francia"]),
    ("italy", &["italien", "italia", "italie"]),
    ("netherlands", &["holland", "niederlande", "paises bajos"]),
    ("belgium", &["belgien", "belgica", "belgique"]),
    ("norway", &["norwegen", "noruega", "norvege"]),
    ("croatia", &["kroatien", "croacia"]),
    ("czechia", &["czech republic", "tschechien"]),
    ("turkiye", &["turkey", "turkei"]),
    ("bosnia herzegovina", &["bosnia and herzegovina", "bosnia"]),
    ("ivory coast", &["cote d ivoire", "cote divoire"]),
    ("congo dr", &["dr congo", "congo"]),
    ("cape verde", &["cabo verde"]),
    ("united states", &["usa"]),
    ("south korea", &["korea republic"]),
    ("north korea", &["korea dpr"]),
];

/// Words that several teams have, so they say too little.
const COMMON: [&str; 51] = [
    "united", "rovers", "county", "athletic", "albion", "wanderers", "hotspur", "sporting", "manchester", "sheffield",
    "bristol", "dundee", "madrid", "prague", "london", "north", "south", "saint", "borussia", "bayer", "eintracht",
    "olympique", "crystal", "queens", "stade", "slovan", "sparta", "slavia", "dinamo", "dynamo", "union", "forest",
    "atletico", "deportivo", "racing", "gimnasia", "estudiantes", "independiente", "central", "juniors", "cordoba", "mendoza", "plata",
    "rotterdam", "istanbul", "santa", "vitoria", "republic", "northern", "africa", "korea",
];

/// A channel that shows a match.
#[derive(Debug, Serialize)]
pub struct OnChannel {
    channel: Channel,
    /// Not of a channel that is named after the match.
    programme: Option<Programme>,
    /// "home", "club", "event", "abroad" or "commentary"
    kind: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Found {
    /// Up to here the guide knows what is on. Channels of later matches aren't known yet.
    until: Option<i64>,
    channels: HashMap<String, Vec<OnChannel>>,
}

/// All that a team can be called, with a space around it.
fn get_names(team: &Team) -> Vec<String> {
    let full = simplify(&team.name);
    let mut names = vec![full.clone(), simplify(&team.short)];
    names.extend(ALSO.iter().filter(|(name, _)| *name == full).flat_map(|(_, also)| also.iter().map(|x| x.to_string())));
    names.extend(full.split(' ').filter(|x| x.chars().count() >= 5 && !COMMON.contains(x)).map(str::to_string));
    names.retain(|x| x.chars().count() > 1);
    names.sort();
    names.dedup();
    names.into_iter().map(|x| format!(" {x} ")).collect()
}

struct Wanted<'a> {
    id: &'a str,
    start: i64,
    home: Vec<String>,
    away: Vec<String>,
}

impl Wanted<'_> {
    /// `text` is simplified, with a space around it.
    fn is_in(&self, text: &str) -> bool {
        [&self.home, &self.away].iter().all(|names| names.iter().any(|x| text.contains(x.as_str())))
    }

    /// Whether they are next to each other, as in "Hull City play host to Leeds United".
    fn is_together_in(&self, text: &str) -> bool {
        let places = |names: &[String]| -> Vec<(usize, usize)> {
            names.iter().flat_map(|x| text.match_indices(x.as_str()).map(|(i, x)| (i, i + x.len()))).collect()
        };
        let away = places(&self.away);
        places(&self.home).iter().any(|a| away.iter().any(|b| b.0.max(a.0).saturating_sub(a.1.min(b.1)) <= TOGETHER))
    }

    fn is_at(&self, programme: &Programme) -> bool {
        (self.start - EARLY..=self.start + LATE).contains(&programme.start) && programme.stop >= self.start + LEAST
    }
}

fn pad(text: &str) -> String {
    format!(" {} ", simplify(text))
}

/// Which of these matches a programme is, if any.
fn find_match<'a, 'b>(programme: &Programme, matches: &'a [Wanted<'b>]) -> Option<&'a Wanted<'b>> {
    let mut at_that_time = matches.iter().filter(|x| x.is_at(programme)).peekable();
    at_that_time.peek()?;
    let at_that_time: Vec<_> = at_that_time.collect();
    let is_old = YEAR.find_iter(&programme.title).filter_map(|x| x.as_str().parse::<i32>().ok()).max().is_some_and(|x| {
        x + 1 < DateTime::from_timestamp(programme.start, 0).unwrap_or_default().year()
    });
    if is_old || OTHER.is_match(&programme.title) || programme.description.to_lowercase().contains("rerun") {
        return None;
    }
    let title = pad(&programme.title);
    if let Some(found) = at_that_time.iter().find(|x| x.is_in(&title)) {
        return Some(found);
    }
    if !FOOTBALL.is_match(&programme.title) {
        return None;
    }
    let description = pad(&programme.description);
    let mut found = at_that_time.into_iter().filter(|x| x.is_together_in(&description));
    // Several is a programme about all of them.
    found.next().filter(|_| found.next().is_none())
}

fn get_kind(guide_id: &str, programme: &Programme) -> &'static str {
    if COMMENTARY.is_match(guide_id) || COMMENTARY.is_match(&programme.title) || COMMENTARY.is_match(&programme.description) {
        return "commentary";
    }
    match guide_id.rsplit_once('.') {
        Some((_, country)) if country == HOME_COUNTRY => "home",
        Some((_, country)) if country.len() == 2 => "abroad",
        _ => "club",
    }
}

fn get_place(kind: &str) -> usize {
    ["home", "event", "club", "abroad", "commentary"].iter().position(|x| *x == kind).unwrap_or(usize::MAX)
}

pub fn find(matches: &[Match]) -> Result<Found> {
    let wanted: Vec<Wanted> = matches
        .iter()
        .filter(|x| x.state != "off")
        .map(|x| Wanted { id: &x.id, start: x.start, home: get_names(&x.home), away: get_names(&x.away) })
        .collect();
    let mut channels = find_in_guide(&wanted)?;
    for (id, more) in find_by_name(&wanted)? {
        channels.entry(id).or_default().extend(more);
    }
    for found in channels.values_mut() {
        found.sort_by_key(|x| (get_place(x.kind), !x.channel.favorite, x.channel.id));
        leave_out_regions(found);
    }
    Ok(Found { until: guide::get_end()?, channels })
}

fn find_in_guide(matches: &[Wanted]) -> Result<HashMap<String, Vec<OnChannel>>> {
    let mut channels: HashMap<String, Vec<OnChannel>> = HashMap::new();
    let times = matches.iter().map(|x| x.start);
    let (Some(first), Some(last)) = (times.clone().min(), times.max()) else { return Ok(channels) };
    let mut found = Vec::new();
    guide::read_programmes(first - EARLY, last + LATE, |source_id, guide_id, programme| {
        if let Some(x) = find_match(&programme, matches) {
            found.push((source_id, guide_id, programme, x.id));
        }
    })?;
    let guides: HashSet<(i64, &str)> = found.iter().map(|(source_id, id, ..)| (*source_id, id.as_str())).collect();
    let known = guide::find_channels(&guides)?;
    let mut seen = HashSet::new();
    for (source_id, guide_id, programme, id) in found {
        let kind = get_kind(&guide_id, &programme);
        let Some(channel) = known.get(&(source_id, guide_id)) else { continue };
        if seen.insert((id, channel.id)) {
            channels.entry(id.to_string()).or_default().push(OnChannel { channel: channel.clone(), programme: Some(programme), kind });
        }
    }
    Ok(channels)
}

/// Such as "UEFA Champions League 02: Porto 20:00 Manchester City 08/09". Those names are as old as the playlist, so the day has to be right.
fn find_by_name(matches: &[Wanted]) -> Result<HashMap<String, Vec<OnChannel>>> {
    let mut found: Vec<(i64, &str)> = Vec::new();
    for (id, _, name) in sql::get_live_names()? {
        let days: Vec<(u32, u32)> = get_days(&name);
        if days.is_empty() || OTHER.is_match(&name) {
            continue;
        }
        let text = pad(&name);
        found.extend(matches.iter().filter(|x| is_on(&days, x.start) && x.is_in(&text)).map(|x| (id, x.id)));
    }
    let ids: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    let known: HashMap<i64, Channel> =
        sql::get_channels_by_ids(&ids)?.into_iter().filter_map(|x| Some((x.id?, x))).collect();
    let mut channels: HashMap<String, Vec<OnChannel>> = HashMap::new();
    for (id, of) in found {
        if let Some(channel) = known.get(&id) {
            channels.entry(of.to_string()).or_default().push(OnChannel { channel: channel.clone(), programme: None, kind: "event" });
        }
    }
    Ok(channels)
}

/// Every day and month in a name.
fn get_days(name: &str) -> Vec<(u32, u32)> {
    let days = DATE.captures_iter(name).filter_map(|x| {
        let get = |names: [&str; 4]| names.iter().find_map(|name| x.name(name)).map(|x| x.as_str().to_lowercase());
        let (day, month) = (get(["d1", "d2", "d3", "d4"])?, get(["m1", "m2", "m3", "m4"])?);
        let month = month.parse().ok().or_else(|| Some(MONTHS.iter().position(|x| *x == month)? as u32 + 1))?;
        Some((day.parse().ok()?, month))
    });
    days.collect()
}

/// Within a day, as they can be written for another part of the world.
fn is_on(days: &[(u32, u32)], start: i64) -> bool {
    let date = DateTime::from_timestamp(start, 0).unwrap_or_default().date_naive();
    days.iter().any(|(day, month)| {
        (date.year() - 1..=date.year() + 1)
            .filter_map(|year| NaiveDate::from_ymd_opt(year, *month, *day))
            .any(|x| (x - date).num_days().abs() <= 1)
    })
}

/// BBC One is there for every part of the country.
fn leave_out_regions(found: &mut Vec<OnChannel>) {
    let names: Vec<String> = found.iter().map(|x| x.channel.name.clone()).collect();
    found.retain(|x| !names.iter().any(|name| is_regional(&x.channel.name, name)));
}

#[cfg(test)]
mod test_channels {
    use super::*;

    const START: i64 = 1_798_572_600;

    fn team(name: &str, short: &str) -> Team {
        Team { name: name.to_string(), short: short.to_string(), ..Default::default() }
    }

    fn wanted(id: &'static str, home: (&str, &str), away: (&str, &str)) -> Wanted<'static> {
        Wanted { id, start: START, home: get_names(&team(home.0, home.1)), away: get_names(&team(away.0, away.1)) }
    }

    fn all() -> Vec<Wanted<'static>> {
        vec![
            wanted("hull", ("Hull City", "Hull"), ("Leeds United", "Leeds")),
            wanted("spurs", ("Tottenham Hotspur", "Spurs"), ("Brighton & Hove Albion", "Brighton")),
            wanted("england", ("Norway", "Norway"), ("England", "England")),
            wanted("turkey", ("Türkiye", "Türkiye"), ("Republic of Ireland", "Rep Ireland")),
            wanted("city", ("Manchester City", "Man City"), ("Paris Saint-Germain", "PSG")),
        ]
    }

    fn find(title: &str, description: &str, from: i64, to: i64) -> Option<&'static str> {
        let programme = Programme {
            title: title.to_string(),
            description: description.to_string(),
            start: START + from * MINUTE,
            stop: START + to * MINUTE,
        };
        find_match(&programme, &all()).map(|x| x.id)
    }

    #[test]
    fn knows_a_match_by_its_teams() {
        assert_eq!(find("Premier League : Hull City v Leeds United", "", -30, 120), Some("hull"));
        assert_eq!(find("PL: Hull vs Leeds", "", 0, 120), Some("hull"));
        assert_eq!(find("Brighton @ Tottenham", "", 0, 120), Some("spurs"));
        assert_eq!(find("UEFA Champions League - Man City vs Paris SG", "", -60, 120), Some("city"));
        assert_eq!(find("Live Premier League Football", "Hull City play host to Leeds United at the MKM Stadium.", -30, 120), Some("hull"));
    }

    #[test]
    fn knows_national_teams() {
        assert_eq!(find("UEFA Nations League: Norway v England", "", -30, 120), Some("england"));
        assert_eq!(find("Live International Football", "England travel to Oslo to face Norway in the quarter-final.", -45, 120), Some("england"));
        assert_eq!(find("Fussball: Norwegen - England", "", 0, 120), Some("england"));
        assert_eq!(find("Turkey v Ireland", "", 0, 120), Some("turkey"));
        assert_eq!(find("Women's Nations League: Norway v England", "", 0, 120), None);
        assert_eq!(find("Under-21 Football: Norway v England", "", 0, 120), None);
        assert_eq!(find("Six Nations Rugby: Ireland v England", "", 0, 120), None);
    }

    #[test]
    fn leaves_out_what_is_not_the_match() {
        let title = "Premier League : Hull City v Leeds United";
        // Another time, or too short.
        assert_eq!(find(title, "", -240, -60), None);
        assert_eq!(find(title, "", 60, 180), None);
        assert_eq!(find(title, "", 0, 30), None);
        assert_eq!(find("Premier League Highlights: Hull City v Leeds United", "", 0, 120), None);
        assert_eq!(find("Women's Super League: Man City v PSG", "", 0, 120), None);
        assert_eq!(find("Premier League 2 : Hull City U21 v Leeds United U21", "", 0, 120), None);
        assert_eq!(find("Premier League 2017: Hull City v Leeds United", "", 0, 120), None);
        assert_eq!(find("Premier League 2026/27: Hull City v Leeds United", "", 0, 120), Some("hull"));
        assert_eq!(find("Manchester United v PSG", "", 0, 120), None);
        // About several matches, or about something else.
        let several = "Hull City v Leeds United, and Tottenham v Brighton.";
        assert_eq!(find("Football Special", several, 0, 120), None);
        assert_eq!(find("The News", "Hull City play Leeds United tonight.", 0, 120), None);
    }

    #[test]
    fn knows_where_a_channel_is_from() {
        let programme = |description: &str| Programme { title: "A v B".into(), description: description.into(), start: 0, stop: 0 };
        assert_eq!(get_kind("skysportsplus.uk", &programme("")), "home");
        assert_eq!(get_kind("arsenal.epl", &programme("")), "club");
        assert_eq!(get_kind("dazn1.es", &programme("")), "abroad");
        assert_eq!(get_kind("lfctv.uk", &programme("Live radio commentary from the ground")), "commentary");
        assert_eq!(get_kind("talksport_tv.uk", &programme("")), "commentary");
    }

    #[test]
    fn reads_the_day_in_a_name() {
        assert_eq!(get_days("UEFA Champions League 06: Porto 20:00 Manchester City 08/09"), [(8, 9)]);
        assert_eq!(get_days("Stan AU 01: Hull City v Tottenham Hotspur @ 15 Dec 06:30 AM Sydney"), [(15, 12)]);
        assert_eq!(get_days("Sky Sports + 01: Tennis Aug 21 3:55 PM BST"), [(21, 8)]);
        assert_eq!(get_days("MLS LP 01 | A vs B (2026-12-13 02:00:00)"), [(13, 12)]);
        assert!(get_days("Sky Sports 24/7").is_empty() || !is_on(&get_days("Sky Sports 24/7"), START));
        assert!(is_on(&[(30, 12)], START) && is_on(&[(28, 12)], START) && !is_on(&[(31, 12)], START));
        // Around New Year.
        assert!(is_on(&[(1, 1)], START + 2 * 24 * 60 * MINUTE));
    }
}
