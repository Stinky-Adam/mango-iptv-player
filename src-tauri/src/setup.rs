//! Adds a playlist, and tells in a way that people understand what is wrong if that fails.

use std::{collections::HashMap, time::Duration};

use anyhow::{Context, Result};
use reqwest::StatusCode;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};
use tokio::{sync::Notify, time::timeout};
use url::Url;

use crate::{library, log, m3u, media_type, refresh::Step, source_type, sql, types::Source, utils, xtream};

const PROGRESS_EVENT: &str = "setup-progress";
const DEFAULT_NAME: &str = "My TV";
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
static CANCEL: Notify = Notify::const_new();

/// The first one, 0, is reaching the provider. Matches `stages` in setup.component.ts
#[derive(Clone, Copy, Serialize)]
#[serde(into = "u8")]
enum Stage {
    Lists = 1,
    Saving = 2,
}

impl From<Stage> for u8 {
    fn from(stage: Stage) -> u8 {
        stage as u8
    }
}

/// Matches `Problem` in problems.ts
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    Address,
    NotFound,
    NoAnswer,
    Login,
    Refused,
    Ended,
    NotProvider,
    Empty,
    Name,
    Cancelled,
    Other,
}

#[derive(Debug, Serialize)]
pub struct Failure {
    problem: Problem,
    details: String,
}

#[derive(Debug, Serialize)]
pub struct Added {
    channels: i64,
    movies: i64,
    series: i64,
    /// Seconds since 1970
    expires: Option<i64>,
}

impl From<Problem> for Failure {
    fn from(problem: Problem) -> Self {
        Failure { problem, details: String::new() }
    }
}

impl From<anyhow::Error> for Failure {
    fn from(error: anyhow::Error) -> Self {
        log::log(format!("Getting a playlist failed: {error:?}"));
        Failure { problem: get_problem(&error), details: format!("{error:#}") }
    }
}

fn get_problem(error: &anyhow::Error) -> Problem {
    let Some(error) = error.chain().find_map(|e| e.downcast_ref::<reqwest::Error>()) else {
        return Problem::Other;
    };
    match error.status() {
        Some(status) if status.is_server_error() => Problem::NoAnswer,
        Some(_) => Problem::Refused,
        None if error.is_timeout() => Problem::NoAnswer,
        None if error.is_builder() => Problem::Address,
        None if error.is_connect() => Problem::NotFound,
        None if error.is_decode() => Problem::NotProvider,
        None => Problem::Other,
    }
}

/// Stops `add_playlist`, unless it is already saving what came in.
pub fn cancel() {
    CANCEL.notify_waiters();
}

pub async fn add_playlist(app: AppHandle, source: Source) -> Result<Added, Failure> {
    let cancelled = CANCEL.notified();
    tokio::select! {
        // If both are ready, the playlist is already there.
        biased;
        result = add(&app, source) => result,
        _ = cancelled => Err(Problem::Cancelled.into()),
    }
}

async fn add(app: &AppHandle, mut source: Source) -> Result<Added, Failure> {
    // Something with the same name would be added to the playlist that has it.
    source.name = match source.name.trim() {
        "" => get_free_name(|name| sql::source_name_exists(name))?,
        name if sql::source_name_exists(name)? => return Err(Problem::Name.into()),
        name => name.to_string(),
    };
    let name = source.name.clone();
    let mut expires = match source.source_type {
        source_type::XTREAM => add_login_or_link(app, source).await?,
        source_type::M3U_LINK => add_link_or_login(app, source).await?,
        _ => {
            tokio::task::spawn_blocking(|| m3u::read_m3u8(source, false, |_| Ok(())))
                .await
                .context("Reading the playlist stopped")?
                .map_err(explain_empty)?;
            None
        }
    };
    let id = sql::get_source_id(&name)?;
    let totals = library::get_totals(vec![id])?;
    if totals.values().sum::<i64>() == 0 {
        sql::delete_source(id)?;
        return Err(Problem::Empty.into());
    }
    if expires.is_none() {
        // Only nice to know, so it doesn't matter if this fails.
        expires = xtream::get_subscription(id).await.ok().and_then(|x| x.expires);
    }
    Ok(describe(&totals, expires))
}

/// Some providers only have one of the two working, whatever they tell their customers.
async fn add_login_or_link(app: &AppHandle, source: Source) -> Result<Option<i64>, Failure> {
    let failure = match add_login(app, source.clone()).await {
        Err(e) if e.problem == Problem::NotProvider => e,
        result => return result,
    };
    for link in get_links(&source)? {
        let source = Source { url: Some(link), source_type: source_type::M3U_LINK, ..source.clone() };
        if add_link(app, source).await.is_ok() {
            return Ok(None);
        }
    }
    Err(failure)
}

async fn add_link_or_login(app: &AppHandle, source: Source) -> Result<Option<i64>, Failure> {
    // The login in a link is much faster, as providers put a whole playlist together for a link.
    let address = get_addresses(source.url.as_deref().unwrap_or_default())?.remove(0);
    let login = xtream::with_login(Source { url: Some(address.into()), ..source.clone() });
    let mut login_failure = None;
    if let Some(login) = login {
        let login = Source { source_type: source_type::XTREAM, use_tvg_id: None, ..login };
        match add_login(app, login).await {
            Ok(expires) => return Ok(expires),
            Err(e) => login_failure = Some(e),
        }
    }
    add_link(app, source).await.map(|_| None).map_err(|failure| {
        // These say more than that a link didn't work.
        login_failure
            .filter(|e| matches!(e.problem, Problem::Login | Problem::Ended))
            .unwrap_or(failure)
    })
}

async fn add_login(app: &AppHandle, mut source: Source) -> Result<Option<i64>, Failure> {
    source.username = source.username.map(|x| x.trim().to_string());
    source.password = source.password.map(|x| x.trim().to_string());
    let expires = sign_in(&mut source).await?;
    report(app, Stage::Lists);
    let report_saving = |step| {
        if matches!(step, Step::Saving { part: 0.0 }) {
            report(app, Stage::Saving);
        }
        Ok(())
    };
    xtream::get_xtream(source, xtream::Saving::New, report_saving).await?;
    Ok(expires)
}

async fn add_link(app: &AppHandle, mut source: Source) -> Result<(), Failure> {
    let mut result = Err(Problem::Address.into());
    for address in get_addresses(source.url.as_deref().unwrap_or_default())? {
        source.url = Some(complete_link(address).to_string());
        result = m3u::download(&source, |_| {
            report(app, Stage::Lists);
            Ok(())
        })
        .await
        .map_err(Failure::from);
        if !matches!(&result, Err(e) if e.problem == Problem::NotFound) {
            break;
        }
    }
    result?;
    report(app, Stage::Saving);
    m3u::read_m3u8(source, false, |_| Ok(())).map_err(explain_empty)
}

fn describe(totals: &HashMap<u8, i64>, expires: Option<i64>) -> Added {
    let get = |kind| totals.get(&kind).copied().unwrap_or_default();
    Added {
        channels: get(media_type::LIVESTREAM),
        movies: get(media_type::MOVIE),
        series: get(media_type::SERIE),
        expires: expires.filter(|x| *x > 0),
    }
}

fn explain_empty(error: anyhow::Error) -> Failure {
    if error.is::<m3u::NoChannels>() { Problem::Empty.into() } else { error.into() }
}

fn report(app: &AppHandle, stage: Stage) {
    let _ = app.emit(PROGRESS_EVENT, stage);
}

fn get_free_name(exists: impl Fn(&str) -> Result<bool>) -> Result<String> {
    let mut name = DEFAULT_NAME.to_string();
    let mut number = 2;
    while exists(&name)? {
        name = format!("{DEFAULT_NAME} {number}");
        number += 1;
    }
    Ok(name)
}

/// What the user can have meant. Many leave out the first part, or have the wrong one.
fn get_addresses(typed: &str) -> Result<Vec<Url>, Failure> {
    let typed = typed.trim();
    let options = match typed.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => {
            vec![format!("https://{rest}"), format!("http://{rest}")]
        }
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => {
            vec![format!("http://{rest}"), format!("https://{rest}")]
        }
        Some(_) => vec![],
        None => vec![format!("http://{typed}"), format!("https://{typed}")],
    };
    let addresses: Vec<Url> = options
        .iter()
        .filter_map(|x| Url::parse(x).ok())
        .filter(|x| x.has_host() && !typed.contains(char::is_whitespace))
        .collect();
    if addresses.is_empty() { Err(Problem::Address.into()) } else { Ok(addresses) }
}

/// The part of the provider's server that answers questions.
fn get_api_address(mut address: Url) -> Url {
    let path = address.path().trim_end_matches('/').to_string();
    let path = match path.rsplit_once('/') {
        // Something else that ends in .php was probably given by the provider on purpose.
        Some((folder, "get.php" | "xmltv.php" | "index.php")) => format!("{folder}/player_api.php"),
        Some((_, file)) if file.ends_with(".php") => path,
        _ => format!("{path}/player_api.php"),
    };
    address.set_path(&path);
    address.set_query(None);
    address.set_fragment(None);
    address
}

/// Every place where the provider can be, the most likely one first.
fn get_api_addresses(typed: &str) -> Result<Vec<String>, Failure> {
    let mut found = Vec::new();
    for address in get_addresses(typed)? {
        let mut root = address.clone();
        root.set_path("");
        for address in [address, root] {
            let address = get_api_address(address).to_string();
            if !found.contains(&address) {
                found.push(address);
            }
        }
    }
    Ok(found)
}

/// Links to the same playlist, for providers that don't answer questions.
fn get_links(source: &Source) -> Result<Vec<String>, Failure> {
    let addresses = get_api_addresses(source.url.as_deref().unwrap_or_default())?;
    let link = |address: &String| {
        let mut url = Url::parse(address).ok()?;
        let folder = url.path().rsplit_once('/')?.0.to_string();
        url.set_path(&format!("{folder}/get.php"));
        url.query_pairs_mut()
            .append_pair("username", source.username.as_deref()?.trim())
            .append_pair("password", source.password.as_deref()?.trim())
            .append_pair("type", "m3u_plus")
            .append_pair("output", "ts");
        Some(url.to_string())
    };
    Ok(addresses.iter().filter_map(link).collect())
}

/// Asks for the version of the playlist that has logos and categories.
fn complete_link(mut link: Url) -> Url {
    if !link.path().ends_with("/get.php") {
        return link;
    }
    let mut parts: Vec<(String, String)> = link.query_pairs().into_owned().collect();
    match parts.iter_mut().find(|(name, _)| name == "type") {
        Some((_, kind)) if kind == "m3u" => *kind = "m3u_plus".into(),
        Some(_) => return link,
        None => parts.push(("type".into(), "m3u_plus".into())),
    }
    link.query_pairs_mut().clear().extend_pairs(parts);
    link
}

/// Finds the provider, and fills in the full address. Returns when the subscription ends.
async fn sign_in(source: &mut Source) -> Result<Option<i64>, Failure> {
    let mut failure = Failure::from(Problem::NotFound);
    for address in get_api_addresses(source.url.as_deref().unwrap_or_default())? {
        source.url = Some(address);
        let result = match ask_status(source).await {
            Ok((status, body)) => check_status(status, &body),
            Err(e) => Err(e),
        };
        match result {
            // Something else may be at the next one.
            Err(e) if e.problem == Problem::NotProvider => failure = e,
            Err(e) if e.problem == Problem::NotFound => {}
            result => return result,
        }
    }
    Err(failure)
}

/// For an address that is changed later. Without checking it, as the provider can be down.
pub fn fix_address(source: &mut Source) {
    let typed = source.url.as_deref().unwrap_or_default();
    let Some(address) = get_addresses(typed).ok().and_then(|x| x.into_iter().next()) else {
        return;
    };
    match source.source_type {
        source_type::XTREAM => source.url = Some(get_api_address(address).to_string()),
        source_type::M3U_LINK => source.url = Some(complete_link(address).to_string()),
        _ => {}
    }
}

async fn ask_status(source: &Source) -> Result<(StatusCode, String), Failure> {
    let url = xtream::build_xtream_url(&mut source.clone())?;
    let client = utils::get_client(&utils::get_user_agent_from_source(source)?)?;
    let answer = async {
        let response = client.get(url).send().await?;
        Ok((response.status(), response.text().await?))
    };
    match timeout(CHECK_TIMEOUT, answer).await {
        Ok(answer) => Ok(answer.map_err(|e: reqwest::Error| anyhow::Error::from(e.without_url()))?),
        Err(_) => Err(Problem::NoAnswer.into()),
    }
}

/// Providers have different ways to say that a login is wrong.
fn check_status(status: StatusCode, body: &str) -> Result<Option<i64>, Failure> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(Problem::Login.into()),
        _ if status.is_server_error() => return Err(Problem::NoAnswer.into()),
        _ if !status.is_success() => return Err(Problem::NotProvider.into()),
        _ => {}
    }
    let Ok(answer) = serde_json::from_str::<Value>(body) else {
        return Err(Problem::NotProvider.into());
    };
    let Some(user) = answer.get("user_info") else {
        let nothing = answer.as_array().is_some_and(Vec::is_empty);
        return Err(if nothing { Problem::Login } else { Problem::NotProvider }.into());
    };
    let text = |name| match user.get(name) {
        Some(Value::String(x)) => x.to_lowercase(),
        Some(Value::Null) | None => String::new(),
        Some(x) => x.to_string(),
    };
    if matches!(text("auth").as_str(), "0" | "false") {
        return Err(Problem::Login.into());
    }
    if matches!(text("status").as_str(), "expired" | "banned" | "disabled") {
        return Err(Problem::Ended.into());
    }
    Ok(text("exp_date").parse().ok())
}

#[cfg(test)]
mod test_setup {
    use super::*;

    #[test]
    fn understands_addresses() {
        let api = |typed| get_api_addresses(typed).unwrap();
        let both = ["http://tv.test:8080/player_api.php", "https://tv.test:8080/player_api.php"];
        assert_eq!(api(" http://tv.test:8080 "), both);
        assert_eq!(api("tv.test:8080/"), both);
        assert_eq!(api("HTTP://tv.test:8080/get.php?username=a&password=b"), both);
        let folder = api("https://tv.test/c/");
        assert_eq!(folder[..2], ["https://tv.test/c/player_api.php", "https://tv.test/player_api.php"]);
        assert_eq!(api("http://tv.test/panel_api.php")[0], "http://tv.test/panel_api.php");
        for wrong in ["", "http://", "not an address", "ftp://tv.test"] {
            assert_eq!(get_addresses(wrong).unwrap_err().problem, Problem::Address, "{wrong}");
        }
    }

    #[test]
    fn completes_links() {
        let link = |typed: &str| complete_link(Url::parse(typed).unwrap()).to_string();
        let full = "http://tv.test/get.php?username=a%26b&password=c&type=m3u_plus";
        assert_eq!(link("http://tv.test/get.php?username=a%26b&password=c&type=m3u"), full);
        assert_eq!(link("http://tv.test/get.php?username=a%26b&password=c"), full);
        assert_eq!(link(&format!("{full}&output=m3u8")), format!("{full}&output=m3u8"));
        assert_eq!(link("http://tv.test/list.m3u?type=m3u"), "http://tv.test/list.m3u?type=m3u");
        let login: Source = serde_json::from_str(
            r#"{"name": "", "url": "tv.test", "username": "a&b", "password": "c", "source_type": 2, "enabled": true}"#,
        )
        .unwrap();
        assert_eq!(get_links(&login).unwrap()[0], format!("{full}&output=ts"));
    }

    #[test]
    fn understands_answers() {
        let check = |status: u16, body: &str| {
            check_status(StatusCode::from_u16(status).unwrap(), body).map_err(|e| e.problem)
        };
        let user = |rest: &str| format!(r#"{{"user_info": {{{rest}}}}}"#);
        let active = r#""auth": 1, "status": "Active", "exp_date""#;
        assert_eq!(check(200, &user(&format!(r#"{active}: "1800000000""#))), Ok(Some(1800000000)));
        assert_eq!(check(200, &user(&format!("{active}: 1800000000"))), Ok(Some(1800000000)));
        assert_eq!(check(200, &user(&format!("{active}: null"))), Ok(None));
        assert_eq!(check(200, &user(r#""auth": 0"#)), Err(Problem::Login));
        assert_eq!(check(200, "[]"), Err(Problem::Login));
        assert_eq!(check(403, ""), Err(Problem::Login));
        assert_eq!(check(200, &user(r#""auth": 1, "status": "Expired""#)), Err(Problem::Ended));
        assert_eq!(check(200, "<html>"), Err(Problem::NotProvider));
        assert_eq!(check(404, ""), Err(Problem::NotProvider));
        assert_eq!(check(502, ""), Err(Problem::NoAnswer));
    }

    #[test]
    fn finds_a_free_name() {
        let taken = ["My TV", "My TV 2"];
        let free = |taken: &[&str]| get_free_name(|name| Ok(taken.contains(&name))).unwrap();
        assert_eq!(free(&[]), "My TV");
        assert_eq!(free(&taken), "My TV 3");
    }
}
