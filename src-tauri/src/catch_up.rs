//! Catch-up: what was on earlier, on channels of which the provider keeps that for some days.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex as StdMutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::{StatusCode, header::CONTENT_TYPE};
use serde::Serialize;

use crate::{
    cache,
    guide::{self, Programme},
    log, sql,
    types::Channel,
    utils, versions::Identity,
    vpn,
    xtream::{self, Listing},
};

/// What most providers keep, for the ones that don't say.
const USUAL_DAYS: i64 = 3;
const MINUTE: i64 = 60;
/// Programmes often end later than the guide says.
const LATE: i64 = 5 * MINUTE;
/// What was on earlier hardly changes, but there is more of it all the time.
const KEEP_LISTINGS: Duration = Duration::from_secs(10 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

const REFUSED: &str = "Your provider says it has catch-up for this channel, but refuses to play it. Only they can fix \
    that: ask them to turn on catch-up for your account";
const GONE: &str = "Your provider doesn't have this programme anymore";
const NO_ANSWER: &str = "Your provider didn't answer. Try again in a moment";

static LISTINGS: LazyLock<StdMutex<HashMap<i64, (Instant, Vec<Listing>)>>> = LazyLock::new(Default::default);

/// A channel that can go back in time.
#[derive(Debug, Serialize)]
pub struct CatchUp {
    channel_id: i64,
    /// The one it comes from. Often only one version of a channel has it.
    from_id: i64,
    days: i64,
}

fn listings() -> MutexGuard<'static, HashMap<i64, (Instant, Vec<Listing>)>> {
    LISTINGS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every channel with catch-up, also when it's another version of it that the provider keeps.
pub fn get_channels() -> Result<Vec<CatchUp>> {
    // This is asked again after a refresh, and another channel can have the same number then.
    listings().clear();
    let channels = sql::get_live_channels()?;
    let mut keepers: HashMap<(i64, Identity), i64> = HashMap::new();
    for x in channels.iter().filter(|x| x.archive) {
        keepers.entry((x.source_id, Identity::new(&x.name, x.group.as_deref()))).or_insert(x.id);
    }
    if keepers.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = keepers.values().copied().collect();
    let days = get_days(&ids)?;
    let found = channels.iter().filter_map(|x| {
        let from_id =
            if x.archive { x.id } else { *keepers.get(&(x.source_id, Identity::new(&x.name, x.group.as_deref())))? };
        Some(CatchUp { channel_id: x.id, from_id, days: days.get(&from_id).copied().unwrap_or(USUAL_DAYS) })
    });
    Ok(found.collect())
}

/// For how long the provider keeps them, as far as it says.
fn get_days(ids: &[i64]) -> Result<HashMap<i64, i64>> {
    let conn = cache::get_guide()?;
    let mut query = conn.prepare("SELECT days FROM catch_up WHERE source_id = ? AND stream_id = ? AND days > 0")?;
    let mut days = HashMap::new();
    for channel in sql::get_channels_by_ids(ids)? {
        let (Some(id), Some(source_id), Some(stream_id)) =
            (channel.id, channel.source_id, xtream::get_stream_id(&channel))
        else {
            continue;
        };
        if let Some(found) = query.query_map([source_id, stream_id as i64], |row| row.get(0))?.next() {
            days.insert(id, found?);
        }
    }
    Ok(days)
}

fn get_channel(id: i64) -> Result<Channel> {
    sql::get_channels_by_ids(&[id])?.pop().context("This channel is no longer in your playlist")
}

async fn get_listings(channel: &Channel) -> Result<Vec<Listing>> {
    let id = channel.id.context("no channel id")?;
    if let Some((at, found)) = listings().get(&id)
        && at.elapsed() < KEEP_LISTINGS
    {
        return Ok(found.clone());
    }
    let found = xtream::get_listings(channel).await?;
    listings().insert(id, (Instant::now(), found.clone()));
    Ok(found)
}

/// What can be watched again, the oldest first. The EPG timeline shows these too from then on, also on the version of the
/// channel that is `shown_on` the page: that can have a guide of its own.
pub async fn get_past(id: i64, shown_on: i64) -> Result<Vec<Programme>> {
    let channel = get_channel(id)?;
    let now = Utc::now().timestamp();
    let mut programmes: Vec<Programme> = get_listings(&channel)
        .await?
        .into_iter()
        .filter(|x| x.archive && x.programme.stop <= now)
        .map(|x| x.programme)
        .collect();
    programmes.sort_by_key(|x| x.start);
    programmes.dedup_by_key(|x| x.start);
    for channel in sql::get_channels_by_ids(&[id, shown_on])? {
        if let Err(e) = guide::add_past(&channel, &programmes) {
            log::log(format!("Failed to keep the earlier programmes: {e:?}"));
        }
    }
    Ok(programmes)
}

/// Ways to ask for it. Which one works differs per provider.
const WAYS: [Way; 3] = [Way::Folders, Way::Script, Way::Playlist];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Folders,
    Script,
    Playlist,
}

/// Where a programme can be played from the start. The `way` is a place in `WAYS`.
pub async fn get_address(id: i64, start: i64, stop: i64, way: usize) -> Result<String> {
    let channel = get_channel(id)?;
    let ahead = get_clock_difference(&get_listings(&channel).await?, start)
        .context("Your provider doesn't say what was on earlier on this channel")?;
    let way = WAYS.get(way).copied().unwrap_or(Way::Folders);
    build_address(&channel, start + ahead, get_minutes(start, stop, Utc::now().timestamp()), way)
}

/// How far the provider's own clock is ahead, in seconds: that is the one it wants the time in. From the programme closest to
/// it, because of summer time.
fn get_clock_difference(listings: &[Listing], start: i64) -> Option<i64> {
    listings.iter().min_by_key(|x| (x.programme.start - start).abs()).map(|x| x.clock - x.programme.start)
}

fn get_minutes(start: i64, stop: i64, now: i64) -> i64 {
    // What is still on is asked for as a whole.
    let end = if stop > now { stop } else { now.min(stop + LATE) };
    ((end - start) as u64).div_ceil(MINUTE as u64).max(1) as i64
}

fn build_address(channel: &Channel, clock: i64, minutes: i64, way: Way) -> Result<String> {
    let source = sql::get_source_from_id(channel.source_id.context("no source id")?)?;
    let stream_id = xtream::get_stream_id(channel).context("no stream id")?.to_string();
    let start = DateTime::from_timestamp(clock, 0).context("no valid time")?.format("%Y-%m-%d:%H-%M").to_string();
    let (mut url, name, password) = xtream::get_origin(source)?;
    let minutes = minutes.to_string();
    if way == Way::Script {
        url.path_segments_mut().map_err(|_| anyhow!("no valid address"))?.pop_if_empty().extend(["streaming", "timeshift.php"]);
        url.query_pairs_mut()
            .append_pair("username", &name)
            .append_pair("password", &password)
            .append_pair("stream", &stream_id)
            .append_pair("start", &start)
            .append_pair("duration", &minutes);
    } else {
        let file = format!("{stream_id}.{}", if way == Way::Playlist { "m3u8" } else { "ts" });
        url.path_segments_mut()
            .map_err(|_| anyhow!("no valid address"))?
            .pop_if_empty()
            .extend(["timeshift", &name, &password, &minutes, &start, &file]);
    }
    Ok(url.into())
}

/// Call after a programme didn't play. Gives a way that does work, or fails with why there is none.
pub async fn find_way(id: i64, start: i64, stop: i64) -> Result<usize> {
    if !vpn::is_ready() {
        bail!("The VPN isn't connected yet");
    }
    let source = sql::get_source_from_id(get_channel(id)?.source_id.context("no source id")?)?;
    let user_agent = utils::get_user_agent_from_source(&source)?;
    let client = vpn::client()?
        .user_agent(user_agent)
        .danger_accept_invalid_certs(true)
        .timeout(CHECK_TIMEOUT)
        .build()?;
    let mut reason = NO_ANSWER;
    for way in 0..WAYS.len() {
        let url = get_address(id, start, stop, way).await?;
        // Only how the answer begins: the rest is a whole programme.
        let Ok(answer) = client.get(url).send().await else { continue };
        let kind = answer.headers().get(CONTENT_TYPE).and_then(|x| x.to_str().ok()).unwrap_or_default();
        if answer.status().is_success() && !kind.starts_with("text/html") && !kind.contains("json") {
            return Ok(way);
        }
        log::log(format!("Catch-up isn't possible with {:?}: {}", WAYS[way], answer.status()));
        reason = match answer.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => REFUSED,
            // The first answer says the most, as not every provider knows all of these ways.
            _ if reason != NO_ANSWER => reason,
            status if status.is_server_error() => NO_ANSWER,
            _ => GONE,
        };
    }
    bail!(reason)
}

#[cfg(test)]
mod test_catch_up {
    use super::*;

    fn listing(start: i64, ahead: i64) -> Listing {
        let programme = Programme { title: String::new(), description: String::new(), start, stop: start + 60 };
        Listing { programme, clock: start + ahead, archive: true }
    }

    #[test]
    fn uses_the_clock_of_the_provider() {
        let listings = [listing(1000, 3600), listing(90_000, 7200)];
        assert_eq!(get_clock_difference(&listings, 2000), Some(3600));
        assert_eq!(get_clock_difference(&listings, 80_000), Some(7200));
        assert_eq!(get_clock_difference(&[], 80_000), None);
    }

    #[test]
    fn asks_for_a_bit_more_than_the_programme() {
        assert_eq!(get_minutes(0, 3600, 100_000), 65);
        // Just over: not into the future.
        assert_eq!(get_minutes(0, 3600, 3660), 61);
        // Still on.
        assert_eq!(get_minutes(0, 3600, 600), 60);
    }
}
