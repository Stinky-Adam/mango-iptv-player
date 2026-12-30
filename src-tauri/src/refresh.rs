//! Gets the newest version of the playlists, and tells the page how far it is.

use anyhow::{Result, anyhow};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
};
use tokio::{sync::Notify, task::block_in_place};

use crate::{
    edits, log, m3u, media_type,
    setup::Failure,
    source_type, sql,
    titles::identify,
    types::{Channel, Source},
    xtream::{self, Saving},
};

/// Of each kind. More than anyone looks through, such as when a provider gives everything another name.
const MAX_NEW: usize = 500;
const PROGRESS_EVENT: &str = "refresh-progress";
/// Ends waiting for the provider.
static CANCEL: Notify = Notify::const_new();
/// The refresh that has to end. Saving looks at this each time it tells how far it is.
static CANCELLED: AtomicU64 = AtomicU64::new(0);

/// Nothing has changed: whatever was being saved is undone.
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// How far one playlist is. Matches `Step` in refresh.service.ts
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    Connecting,
    Lists { received: u8, total: u8 },
    /// In bytes. If the provider doesn't say how much there is, `total` is what it was last time.
    Download { received: u64, total: Option<u64>, exact: bool },
    /// From 0 to 1.
    Saving { part: f64 },
}

#[derive(Clone, Serialize)]
struct Progress<'a> {
    name: &'a str,
    /// Counted from 0.
    place: usize,
    count: usize,
    #[serde(flatten)]
    step: Step,
}

#[derive(Serialize)]
pub struct Outcome {
    name: String,
    failure: Option<Failure>,
    /// What wasn't there before.
    added: Vec<Channel>,
}

/// Stops the `refresh` with this number, also if it still has to start. The playlist it is working
/// on stays as it was.
pub fn cancel(id: u64) {
    CANCELLED.store(id, Ordering::Relaxed);
    CANCEL.notify_waiters();
}

/// Refreshes all playlists, or only one. Nothing comes back when it was cancelled.
/// `id` is for `cancel`, and different every time.
pub async fn refresh(app: AppHandle, id: u64, only: Option<i64>) -> Result<Option<Vec<Outcome>>> {
    let sources: Vec<Source> = sql::get_sources()?
        .into_iter()
        .filter(|x| x.source_type != source_type::CUSTOM && (only.is_none() || x.id == only))
        .collect();
    let cancelled = CANCEL.notified();
    tokio::select! {
        // If both are ready, everything is already there.
        biased;
        outcomes = refresh_each(&app, id, sources) => Ok(outcomes),
        _ = cancelled => Ok(None),
    }
}

async fn refresh_each(app: &AppHandle, id: u64, sources: Vec<Source>) -> Option<Vec<Outcome>> {
    let count = sources.len();
    let mut outcomes = Vec::with_capacity(count);
    for (place, source) in sources.into_iter().enumerate() {
        let name = source.name.clone();
        let source_id = source.id.unwrap_or_default();
        let before = block_in_place(|| sql::get_names_and_urls(source_id));
        let report = |step| {
            if CANCELLED.load(Ordering::Relaxed) == id {
                return Err(Cancelled.into());
            }
            let progress = Progress { name: &name, place, count, step };
            _ = app
                .emit(PROGRESS_EVENT, progress)
                .map_err(|e| log::log(format!("{e:?}")));
            Ok(())
        };
        // One that fails doesn't stop the others, and keeps what it had.
        let failure = match refresh_source(source, report).await {
            Err(e) if e.is::<Cancelled>() => return None,
            result => result.err().map(Failure::from),
        };
        // The refresh is done, so this isn't worth failing for.
        let added = block_in_place(|| find_new(source_id, &before?)).unwrap_or_else(|e| {
            log::log(format!("Failed to look for what is new: {e:?}"));
            Vec::new()
        });
        outcomes.push(Outcome { name: name.clone(), failure, added });
    }
    Some(outcomes)
}

fn find_new(source_id: i64, before: &HashSet<(u8, String)>) -> Result<Vec<Channel>> {
    let had: HashSet<u8> = before.iter().map(|x| x.0).collect();
    let titles: HashSet<_> = before.iter().filter(|x| x.0 != media_type::LIVESTREAM).map(|x| (x.0, identify(&x.1))).collect();
    let mut counts: HashMap<u8, usize> = HashMap::new();
    let mut seen = HashSet::new();
    sql::find_shown(source_id, |x| {
        if !had.contains(&x.media_type) || !is_new(x, before) || titles.contains(&(x.media_type, identify(&x.name))) || !seen.insert((x.media_type, x.name.clone())) {
            return false;
        }
        let count = counts.entry(x.media_type).or_default();
        *count += 1;
        *count <= MAX_NEW
    })
}

/// Some channels are named after what is on, so another name for the same address isn't new.
fn is_new(channel: &Channel, before: &HashSet<(u8, String)>) -> bool {
    let known = |x: &String| before.contains(&(channel.media_type, x.clone()));
    !known(&channel.name) && !channel.url.as_ref().is_some_and(known)
}

async fn refresh_source(
    source: Source,
    report: impl Fn(Step) -> Result<()> + Send + Sync,
) -> Result<()> {
    report(Step::Connecting)?;
    let id = source.id;
    match source.source_type {
        source_type::M3U => block_in_place(|| m3u::read_m3u8(source, true, report))?,
        source_type::M3U_LINK => {
            if !switch_to_login(&source, &report).await? {
                m3u::download(&source, &report).await?;
                block_in_place(|| m3u::read_m3u8(source, true, report))?;
            }
        }
        source_type::XTREAM => xtream::get_xtream(source, Saving::Refresh, report).await?,
        _ => return Err(anyhow!("invalid source_type")),
    }
    edits::reload()?;
    if let Some(id) = id {
        sql::update_source_last_updated(id)?;
    }
    Ok(())
}

/// Most links to a playlist contain a login, which gets the same in a tenth of the time: providers
/// put a whole playlist together again for every link. False if this one has to stay a link.
async fn switch_to_login(
    source: &Source,
    report: impl Fn(Step) -> Result<()> + Send + Sync,
) -> Result<bool> {
    let Some(login) = xtream::with_login(source.clone()) else {
        return Ok(false);
    };
    let login = Source { source_type: source_type::XTREAM, use_tvg_id: None, ..login };
    match xtream::get_xtream(login, Saving::Switch, report).await {
        Ok(()) => Ok(true),
        Err(e) if e.is::<Cancelled>() => Err(e),
        Err(e) => {
            log::log(format!("Stays a playlist link: {e:?}"));
            Ok(false)
        }
    }
}

#[cfg(test)]
mod test_refresh {
    use super::*;
    use serde_json::json;

    #[test]
    fn knows_what_is_new() {
        let before = HashSet::from([(0, "Event 1: A v B".to_string()), (0, "http://x/1".to_string()), (1, "Heat".to_string())]);
        let is_new = |kind: u8, name: &str, url: &str| {
            let channel = json!({"name": name, "url": url, "media_type": kind, "favorite": false});
            is_new(&serde_json::from_value(channel).unwrap(), &before)
        };
        assert!(is_new(0, "Sky Two", "http://x/2"));
        assert!(!is_new(0, "Event 1: C v D", "http://x/1"));
        assert!(!is_new(1, "Heat", "http://y/9"));
        // The same name, but another kind.
        assert!(is_new(2, "Heat", "http://x/1"));
    }
}
