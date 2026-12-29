//! Reads what ESPN gives. Every part of it may be missing.

use anyhow::{Context, Result};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_LEADERS: usize = 10;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub short: String,
    pub badge: Option<String>,
    /// The last five matches, the newest first: W, D and L.
    pub form: String,
    /// Not before the match starts.
    pub score: Option<i64>,
    pub penalties: Option<i64>,
    /// Of both matches together, when there are two.
    pub aggregate: Option<i64>,
    pub winner: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Moment {
    /// Such as 45'+2'
    pub minute: String,
    /// "goal", "own-goal", "penalty", "missed-penalty", "yellow", "red" or "substitution"
    pub kind: String,
    pub home: bool,
    pub player: String,
    /// Who gave the pass, or who came off.
    pub other: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Match {
    pub id: String,
    pub competition: String,
    pub start: i64,
    /// The day is known, but the time isn't.
    pub time_unknown: bool,
    /// "before", "playing", "over" or "off"
    pub state: String,
    /// Such as 63', Half-time, Full time or Postponed.
    pub status: String,
    /// Such as Third round, 1st leg.
    pub round: Option<String>,
    pub venue: Option<String>,
    pub city: Option<String>,
    pub home: Team,
    pub away: Team,
    /// Goals and red cards.
    pub moments: Vec<Moment>,
}

impl Match {
    pub fn is_over(&self) -> bool {
        self.state == "over" || self.state == "off"
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Table {
    pub name: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Row {
    place: i64,
    team: Team,
    played: i64,
    won: i64,
    drawn: i64,
    lost: i64,
    scored: i64,
    conceded: i64,
    points: i64,
    /// What this place is good for, such as Champions League.
    note: Option<String>,
    color: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Leader {
    /// "goals" or "assists"
    kind: String,
    name: String,
    team: String,
    badge: Option<String>,
    count: i64,
    matches: Option<i64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Details {
    referee: Option<String>,
    attendance: Option<i64>,
    moments: Vec<Moment>,
    stats: Vec<Stat>,
    home: Side,
    away: Side,
    /// The last matches between these two.
    earlier: Vec<Earlier>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Stat {
    name: String,
    home: f64,
    away: f64,
    percent: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Side {
    formation: Option<String>,
    players: Vec<Player>,
    form: Vec<Recent>,
    /// Who made the most goals this season, and how many.
    scorer: Option<(String, i64)>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Player {
    name: String,
    number: Option<String>,
    position: String,
    starts: bool,
    came_on: bool,
    went_off: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Recent {
    /// W, D or L.
    result: String,
    own: i64,
    other: i64,
    opponent: String,
    badge: Option<String>,
    at_home: bool,
    start: Option<i64>,
    competition: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Earlier {
    start: Option<i64>,
    home: String,
    away: String,
    home_score: i64,
    away_score: i64,
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Numbers are often written as text.
fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().trim_start_matches('+').trim_end_matches('%').parse().ok())
}

fn whole(value: &Value) -> Option<i64> {
    number(value).map(|x| x.round() as i64)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Such as "2026-12-29T19:30Z", with or without seconds.
fn time(value: &Value) -> Option<i64> {
    let text = value.as_str()?.trim_end_matches('Z');
    let time = NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f"));
    Some(time.ok()?.and_utc().timestamp())
}

/// "third-round" is Third round.
fn tidy(slug: &str) -> String {
    let words = slug.replace('-', " ").replace("promotionrelegation", "promotion or relegation");
    let mut letters = words.chars();
    letters.next().map(|x| x.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

fn read_team(value: &Value) -> Team {
    let name = text(&value["displayName"]).unwrap_or_default();
    Team {
        id: text(&value["id"]).unwrap_or_default(),
        short: text(&value["shortDisplayName"]).unwrap_or_else(|| name.clone()),
        badge: text(&value["logo"]).or_else(|| text(&value["logos"][0]["href"])),
        name,
        ..Default::default()
    }
}

pub fn read_matches(page: &Value, competition: &str) -> Result<Vec<Match>> {
    let events = page["events"].as_array().context("There are no matches in the answer")?;
    Ok(events.iter().filter_map(|x| read_match(x, competition)).collect())
}

fn read_match(event: &Value, competition: &str) -> Option<Match> {
    let game = &event["competitions"][0];
    let kind = event["status"]["type"]["name"].as_str().unwrap_or_default();
    let (state, status) = read_status(&event["status"]);
    let find = |side: &str| list(&game["competitors"]).iter().find(|x| x["homeAway"] == side);
    let (home, away) = (find("home")?, find("away")?);
    let read = |x: &Value| {
        let has_score = state == "playing" || state == "over";
        Team {
            form: text(&x["form"]).unwrap_or_default(),
            score: whole(&x["score"]).filter(|_| has_score),
            penalties: whole(&x["shootoutScore"]).filter(|_| has_score && (kind.contains("PEN") || kind.contains("SHOOTOUT"))),
            aggregate: whole(&x["aggregateScore"]),
            winner: x["winner"] == true,
            ..read_team(&x["team"])
        }
    };
    let home_id = home["team"]["id"].clone();
    Some(Match {
        id: text(&event["id"])?,
        competition: competition.to_string(),
        start: time(&event["date"])?,
        time_unknown: game["timeValid"] == false,
        state: state.to_string(),
        status,
        round: read_round(event, game),
        venue: text(&game["venue"]["fullName"]),
        city: text(&game["venue"]["address"]["city"]),
        home: read(home),
        away: read(away),
        moments: list(&game["details"]).iter().filter_map(|x| read_moment(x, &home_id)).filter(|x| x.kind != "yellow").collect(),
    })
}

fn read_status(status: &Value) -> (&'static str, String) {
    let kind = &status["type"];
    let name = kind["name"].as_str().unwrap_or_default();
    let clock = text(&status["displayClock"]).unwrap_or_default();
    for (part, words) in [("POSTPONED", "Postponed"), ("CANCEL", "Cancelled"), ("ABANDONED", "Abandoned"), ("SUSPENDED", "Suspended")] {
        if name.contains(part) {
            return ("off", words.to_string());
        }
    }
    match kind["state"].as_str() {
        Some("in") if name.contains("HALFTIME") => ("playing", "Half-time".to_string()),
        Some("in") if name.contains("SHOOTOUT") => ("playing", "Penalties".to_string()),
        Some("in") if name.contains("DELAYED") => ("playing", "Delayed".to_string()),
        Some("in") => ("playing", clock),
        Some("post") if name.contains("PEN") => ("over", "After penalties".to_string()),
        Some("post") if name.contains("AET") || name.contains("EXTRA") => ("over", "After extra time".to_string()),
        Some("post") => ("over", "Full time".to_string()),
        _ => ("before", String::new()),
    }
}

/// Leagues only have the name of the season there.
fn read_round(event: &Value, game: &Value) -> Option<String> {
    let slug = event["season"]["slug"].as_str().unwrap_or_default();
    let is_season = slug.starts_with("20") || ["regular-season", "first-phase"].contains(&slug);
    let round = (!slug.is_empty() && !is_season).then(|| tidy(slug));
    let leg = text(&game["leg"]["displayValue"]).map(|x| x.to_lowercase());
    match (round, leg) {
        (Some(round), Some(leg)) => Some(format!("{round}, {leg}")),
        (round, leg) => round.or(leg),
    }
}

/// From the list of matches, or from the page of one match: those are written a bit differently.
fn read_moment(value: &Value, home_id: &Value) -> Option<Moment> {
    let kind = value["type"]["type"].as_str().or(value["type"]["text"].as_str())?.to_lowercase();
    let people: Vec<String> = match value["participants"].as_array() {
        Some(people) => people.iter().filter_map(|x| text(&x["athlete"]["displayName"])).collect(),
        None => list(&value["athletesInvolved"]).iter().filter_map(|x| text(&x["displayName"])).collect(),
    };
    let scored = value["scoringPlay"] == true;
    let kind = if value["shootout"] == true {
        return None;
    } else if value["ownGoal"] == true || kind.contains("own goal") || kind.contains("own-goal") {
        "own-goal"
    } else if kind.contains("penalty") {
        if scored { "penalty" } else { "missed-penalty" }
    } else if scored || kind.starts_with("goal") {
        "goal"
    } else if kind.contains("red") && kind.contains("card") {
        "red"
    } else if kind.contains("yellow") && kind.contains("card") {
        "yellow"
    } else if kind.contains("substitution") {
        "substitution"
    } else {
        return None;
    };
    let mut people = people.into_iter();
    Some(Moment {
        minute: text(&value["clock"]["displayValue"]).unwrap_or_default(),
        kind: kind.to_string(),
        home: &value["team"]["id"] == home_id,
        player: people.next()?,
        other: people.next(),
    })
}

pub fn read_tables(page: &Value) -> Vec<Table> {
    let groups = match list(&page["children"]) {
        [] => std::slice::from_ref(page),
        groups => groups,
    };
    let tables = groups.iter().map(|group| {
        let mut rows: Vec<Row> = list(&group["standings"]["entries"]).iter().map(read_row).collect();
        rows.sort_by_key(|x| x.place);
        Table { name: text(&group["name"]).unwrap_or_default(), rows }
    });
    tables.filter(|x| !x.rows.is_empty()).collect()
}

fn read_row(entry: &Value) -> Row {
    let get = |name: &str| {
        let stat = list(&entry["stats"]).iter().find(|x| x["name"] == name);
        stat.and_then(|x| whole(&x["value"]).or_else(|| whole(&x["displayValue"]))).unwrap_or(0)
    };
    Row {
        place: get("rank"),
        team: read_team(&entry["team"]),
        played: get("gamesPlayed"),
        won: get("wins"),
        drawn: get("ties"),
        lost: get("losses"),
        scored: get("pointsFor"),
        conceded: get("pointsAgainst"),
        points: get("points"),
        note: text(&entry["note"]["description"]),
        // It ends up in the style of the page.
        color: text(&entry["note"]["color"]).filter(|x| x.starts_with('#') && x[1..].bytes().all(|x| x.is_ascii_hexdigit())),
    }
}

pub fn read_leaders(page: &Value) -> Vec<Leader> {
    let mut leaders = Vec::new();
    for (kind, name) in [("goals", "goalsLeaders"), ("assists", "assistsLeaders")] {
        let Some(stat) = list(&page["stats"]).iter().find(|x| x["name"] == name) else { continue };
        leaders.extend(list(&stat["leaders"]).iter().take(MAX_LEADERS).filter_map(|x| {
            let team = read_team(&x["athlete"]["team"]);
            Some(Leader {
                kind: kind.to_string(),
                name: text(&x["athlete"]["displayName"])?,
                team: team.name,
                badge: team.badge,
                count: whole(&x["value"])?,
                // "Matches: 17, Goals: 16"
                matches: x["displayValue"].as_str().and_then(|x| x.split(',').next()?.split(':').nth(1)?.trim().parse().ok()),
            })
        }));
    }
    leaders
}

/// Their names there and here. The rest says little to most people.
const STATS: [(&str, &str); 9] = [
    ("possessionPct", "Possession"),
    ("totalShots", "Shots"),
    ("shotsOnTarget", "Shots on target"),
    ("wonCorners", "Corners"),
    ("saves", "Saves"),
    ("accuratePasses", "Accurate passes"),
    ("foulsCommitted", "Fouls"),
    ("offsides", "Offsides"),
    ("yellowCards", "Yellow cards"),
];

pub fn read_details(page: &Value) -> Details {
    let teams = list(&page["header"]["competitions"][0]["competitors"]);
    let id = |side: &str| {
        let team = teams.iter().find(|x| x["homeAway"] == side);
        team.map(|x| if x["team"]["id"].is_null() { x["id"].clone() } else { x["team"]["id"].clone() }).unwrap_or_default()
    };
    let (home, away) = (id("home"), id("away"));
    let officials = list(&page["gameInfo"]["officials"]);
    let referee = officials.iter().find(|x| x["position"]["name"].as_str().is_none_or(|x| x == "Referee"));
    Details {
        referee: referee.and_then(|x| text(&x["displayName"]).or_else(|| text(&x["fullName"]))),
        // Often 0 until somebody fills it in.
        attendance: whole(&page["gameInfo"]["attendance"]).filter(|x| *x > 0),
        moments: list(&page["keyEvents"]).iter().filter_map(|x| read_moment(x, &home)).collect(),
        stats: read_stats(page, &home, &away),
        home: read_side(page, &home),
        away: read_side(page, &away),
        earlier: read_earlier(page),
    }
}

fn find_team<'a>(items: &'a Value, id: &Value) -> &'a Value {
    list(items).iter().find(|x| &x["team"]["id"] == id).unwrap_or(&Value::Null)
}

fn read_stats(page: &Value, home: &Value, away: &Value) -> Vec<Stat> {
    let get = |team: &Value, name: &str| {
        let stats = &find_team(&page["boxscore"]["teams"], team)["statistics"];
        let stat = list(stats).iter().find(|x| x["name"] == name)?;
        number(&stat["displayValue"])
    };
    let stats: Vec<Stat> = STATS
        .iter()
        .filter_map(|(key, name)| {
            let percent = *key == "possessionPct";
            Some(Stat { name: name.to_string(), home: get(home, key)?, away: get(away, key)?, percent })
        })
        .collect();
    // Before the match, everything is 0.
    if stats.iter().all(|x| x.home + x.away == 0.0) { Vec::new() } else { stats }
}

fn read_side(page: &Value, id: &Value) -> Side {
    let roster = find_team(&page["rosters"], id);
    let players = list(&roster["roster"]).iter().filter_map(|x| {
        Some(Player {
            name: text(&x["athlete"]["displayName"])?,
            number: text(&x["jersey"]),
            position: text(&x["position"]["name"]).unwrap_or_default(),
            starts: x["starter"] == true,
            came_on: is_set(&x["subbedIn"]),
            went_off: is_set(&x["subbedOut"]),
        })
    });
    let leaders = &find_team(&page["leaders"], id)["leaders"];
    let goals = list(leaders).iter().find(|x| x["name"] == "goalsLeaders" || x["name"] == "goals").unwrap_or(&Value::Null);
    let best = &goals["leaders"][0];
    Side {
        formation: text(&roster["formation"]),
        players: players.collect(),
        form: list(&find_team(&page["lastFiveGames"], id)["events"]).iter().filter_map(|x| read_recent(x, id)).collect(),
        scorer: text(&best["athlete"]["displayName"])
            .zip(whole(&best["mainStat"]["value"]).or_else(|| whole(&best["value"])))
            .filter(|(_, goals)| *goals > 0),
    }
}

/// Either true, or an object that says so.
fn is_set(value: &Value) -> bool {
    value == true || value["didSub"] == true
}

fn read_recent(game: &Value, id: &Value) -> Option<Recent> {
    let at_home = &game["homeTeamId"] == id;
    let (home, away) = (whole(&game["homeTeamScore"])?, whole(&game["awayTeamScore"])?);
    let (own, other) = if at_home { (home, away) } else { (away, home) };
    let opponent = read_team(&game["opponent"]);
    Some(Recent {
        result: text(&game["gameResult"])?,
        own,
        other,
        opponent: opponent.name,
        badge: opponent.badge,
        at_home,
        start: time(&game["gameDate"]),
        competition: text(&game["leagueName"]),
    })
}

fn read_earlier(page: &Value) -> Vec<Earlier> {
    let series = list(&page["seasonseries"]).iter().find(|x| x["type"] == "head-to-head").unwrap_or(&Value::Null);
    let mut earlier: Vec<Earlier> = list(&series["events"])
        .iter()
        .filter(|x| x["statusType"]["completed"] == true)
        .filter_map(|x| {
            let find = |side: &str| list(&x["competitors"]).iter().find(|x| x["homeAway"] == side);
            let (home, away) = (find("home")?, find("away")?);
            Some(Earlier {
                start: time(&x["date"]),
                home: read_team(&home["team"]).name,
                away: read_team(&away["team"]).name,
                home_score: whole(&home["score"])?,
                away_score: whole(&away["score"])?,
            })
        })
        .collect();
    earlier.sort_by_key(|x| std::cmp::Reverse(x.start));
    earlier
}

#[cfg(test)]
mod test_espn {
    use super::*;
    use serde_json::json;

    fn event(status: Value, extra: Value) -> Value {
        let mut event = json!({
            "id": "7", "date": "2026-12-29T19:30Z", "season": {"slug": "third-round"}, "status": status,
            "competitions": [{
                "timeValid": true, "venue": {"fullName": "The MKM Stadium", "address": {"city": "Hull"}},
                "competitors": [
                    {"homeAway": "away", "score": "1", "form": "LWDWL", "team": {"id": "2", "displayName": "Leeds United", "shortDisplayName": "Leeds"}},
                    {"homeAway": "home", "score": "2", "winner": true, "team": {"id": "1", "displayName": "Hull City", "logo": "x/500/1.png"}}],
                "details": [
                    {"type": {"text": "Goal - Header"}, "clock": {"displayValue": "9'"}, "team": {"id": "1"}, "scoringPlay": true, "athletesInvolved": [{"displayName": "A"}]},
                    {"type": {"text": "Yellow Card"}, "clock": {"displayValue": "10'"}, "team": {"id": "1"}, "athletesInvolved": [{"displayName": "B"}]},
                    {"type": {"text": "Own Goal"}, "clock": {"displayValue": "11'"}, "team": {"id": "2"}, "scoringPlay": true, "ownGoal": true, "athletesInvolved": [{"displayName": "C"}]}],
            }],
        });
        for (key, value) in extra.as_object().unwrap() {
            event["competitions"][0][key] = value.clone();
        }
        event
    }

    #[test]
    fn reads_a_match() {
        let status = json!({"displayClock": "63'", "type": {"name": "STATUS_SECOND_HALF", "state": "in"}});
        let page = json!({"events": [event(status, json!({"leg": {"displayValue": "1st Leg"}})), {"id": "broken"}]});
        let found = read_matches(&page, "eng.fa").unwrap();
        assert_eq!(found.len(), 1);
        let x = &found[0];
        assert_eq!((x.state.as_str(), x.status.as_str(), x.start), ("playing", "63'", 1798572600));
        assert_eq!(x.round.as_deref(), Some("Third round, 1st leg"));
        assert_eq!((x.home.name.as_str(), x.home.score, x.away.score), ("Hull City", Some(2), Some(1)));
        assert_eq!((x.home.short.as_str(), x.away.short.as_str(), x.away.form.as_str()), ("Hull City", "Leeds", "LWDWL"));
        let moments: Vec<_> = x.moments.iter().map(|x| (x.kind.as_str(), x.home, x.player.as_str())).collect();
        assert_eq!(moments, [("goal", true, "A"), ("own-goal", false, "C")]);
    }

    #[test]
    fn has_no_score_before_the_start() {
        let read = |name: &str, state: &str| {
            let status = json!({"displayClock": "0'", "type": {"name": name, "state": state}});
            read_match(&event(status, json!({})), "eng.1").unwrap()
        };
        let before = read("STATUS_SCHEDULED", "pre");
        assert_eq!((before.state.as_str(), before.status.as_str(), before.home.score), ("before", "", None));
        let off = read("STATUS_POSTPONED", "post");
        assert_eq!((off.state.as_str(), off.status.as_str(), off.home.score, off.is_over()), ("off", "Postponed", None, true));
        assert_eq!(read("STATUS_FULL_TIME", "post").status, "Full time");
        assert_eq!(read("STATUS_FINAL_PEN", "post").status, "After penalties");
    }

    #[test]
    fn an_empty_answer_gives_nothing() {
        assert!(read_matches(&json!({}), "eng.1").is_err());
        assert!(read_tables(&json!({})).is_empty() && read_leaders(&json!({})).is_empty());
        assert!(read_details(&json!({})).stats.is_empty());
    }

    #[test]
    fn sorts_a_table() {
        let row = |place: i64, color: &str| json!({
            "team": {"displayName": format!("Team {place}")}, "note": {"color": color, "description": "Up"},
            "stats": [{"name": "rank", "value": place}, {"name": "points", "displayValue": "38"}]});
        let page = json!({"children": [{"name": "League", "standings": {"entries": [row(2, "red;x"), row(1, "#81D6AC")]}}]});
        let tables = read_tables(&page);
        let rows: Vec<_> = tables[0].rows.iter().map(|x| (x.place, x.points, x.color.as_deref())).collect();
        assert_eq!(rows, [(1, 38, Some("#81D6AC")), (2, 38, None)]);
    }
}
