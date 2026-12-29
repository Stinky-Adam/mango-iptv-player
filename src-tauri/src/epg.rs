use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::{self, sleep},
    time::Duration,
};

use anyhow::{Context, Result};
use chrono::Local;
use tauri::{AppHandle, State};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Mutex;

use crate::{
    log, sql,
    types::{AppState, EPGNotify},
    utils,
};

pub fn poll(mut to_watch: Vec<EPGNotify>, stop: Arc<AtomicBool>, app: AppHandle) -> Result<()> {
    while !stop.load(Relaxed) && !to_watch.is_empty() {
        to_watch.retain(|epg| {
            if !is_due(epg, Local::now().timestamp()) {
                return true;
            }
            if let Err(e) = notify(epg, &app).context("Failed to notify EPG") {
                log::log(format!("{:?}", e));
            }
            // It may not have started yet, and this shouldn't be told twice.
            if let Err(e) = sql::remove_epg(epg.epg_id.clone()) {
                log::log(format!("{:?}", e));
            }
            false
        });
        sleep(Duration::from_secs(1));
    }
    Ok(())
}

fn notify(epg: &EPGNotify, app: &AppHandle) -> Result<()> {
    let (title, body) = get_text(epg, Local::now().timestamp())?;
    app.notification().builder().title(title).body(body).show()?;
    Ok(())
}

fn is_due(epg: &EPGNotify, now: i64) -> bool {
    now >= epg.start_timestamp - epg.minutes_before * 60
}

/// By how long it really takes, as the app may have been closed at the chosen moment.
fn get_text(epg: &EPGNotify, now: i64) -> Result<(String, String)> {
    let EPGNotify { title, channel_name, start_timestamp, .. } = epg;
    let minutes = (start_timestamp - now + 30).div_euclid(60);
    if minutes <= 0 {
        return Ok((format!("LIVE: {title}"), format!("Watch on {channel_name}")));
    }
    let unit = if minutes == 1 { "minute" } else { "minutes" };
    let clock = utils::get_local_time(*start_timestamp)?.format("%H:%M");
    Ok((format!("In {minutes} {unit}: {title}"), format!("Starts at {clock} on {channel_name}")))
}

pub async fn add_epg(
    state: State<'_, Mutex<AppState>>,
    app: AppHandle,
    epg: EPGNotify,
) -> Result<()> {
    let mut state = state.lock().await;
    if state.thread_handle.is_some() {
        state.notify_stop.store(true, Relaxed);
        let _ = state
            .thread_handle
            .take()
            .context("no thread in option")?
            .join();
    }
    state.notify_stop.store(false, Relaxed);
    let stop = state.notify_stop.clone();
    sql::clean_epgs()?;
    sql::add_epg(epg)?;
    let list = sql::get_epgs()?;
    state
        .thread_handle
        .replace(thread::spawn(|| poll(list, stop, app)));
    Ok(())
}

pub async fn remove_epg(
    state: State<'_, Mutex<AppState>>,
    app: AppHandle,
    epg_id: String,
) -> Result<()> {
    let mut state = state.lock().await;
    if state.thread_handle.is_some() {
        state.notify_stop.store(true, Relaxed);
        let _ = state
            .thread_handle
            .take()
            .context("no thread in option")?
            .join();
    }
    state.notify_stop.store(false, Relaxed);
    let stop = state.notify_stop.clone();
    sql::clean_epgs()?;
    sql::remove_epg(epg_id)?;
    let list = sql::get_epgs()?;
    if list.len() == 0 {
        return Ok(());
    }
    state
        .thread_handle
        .replace(thread::spawn(|| poll(list, stop, app)));
    Ok(())
}

pub async fn on_start_check_epg(state: State<'_, Mutex<AppState>>, app: AppHandle) -> Result<()> {
    sql::clean_epgs()?;
    let list = sql::get_epgs()?;
    if list.len() == 0 {
        return Ok(());
    }
    let mut state = state.lock().await;
    state.notify_stop.store(false, Relaxed);
    let stop = state.notify_stop.clone();
    state
        .thread_handle
        .replace(thread::spawn(|| poll(list, stop, app)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_800_000_000;

    fn get_reminder(minutes_before: i64) -> EPGNotify {
        EPGNotify {
            epg_id: "One|1800000000".into(),
            title: "The News".into(),
            start_timestamp: START,
            channel_name: "One".into(),
            minutes_before,
        }
    }

    #[test]
    fn comes_at_the_chosen_moment() {
        for minutes in [0, 5, 15, 30] {
            let reminder = get_reminder(minutes);
            assert!(!is_due(&reminder, START - minutes * 60 - 1));
            assert!(is_due(&reminder, START - minutes * 60));
            assert!(is_due(&reminder, START));
        }
    }

    #[test]
    fn says_how_long_it_takes() {
        let get_title = |before, now| get_text(&get_reminder(before), now).unwrap().0;
        assert_eq!(get_title(0, START), "LIVE: The News");
        assert_eq!(get_title(0, START + 1), "LIVE: The News");
        assert_eq!(get_title(15, START - 15 * 60), "In 15 minutes: The News");
        assert_eq!(get_title(15, START - 15 * 60 + 1), "In 15 minutes: The News");
        // The app was opened later than that.
        assert_eq!(get_title(15, START - 61), "In 1 minute: The News");
        assert_eq!(get_title(15, START - 10), "LIVE: The News");
        let body = get_text(&get_reminder(5), START - 300).unwrap().1;
        assert!(body.starts_with("Starts at ") && body.ends_with(" on One"), "{body}");
    }
}
