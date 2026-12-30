//! The video in the window, as `Keeper` uses it.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter};
use tokio::time::Instant;

use super::keeper::{News, Video, View};
use crate::embedded::{Active, Player, get_buffer, seek, with_player};
use crate::media_type;

const EVENT: &str = "speaker-news";

pub struct Picture {
    app: AppHandle,
    active: Arc<Active>,
}

#[derive(Serialize, Clone)]
struct SessionNews<'a> {
    session: u32,
    #[serde(flatten)]
    news: &'a News,
}

impl Picture {
    pub fn new(app: AppHandle, active: Arc<Active>) -> Self {
        Self { app, active }
    }

    async fn with<T: Send + 'static>(&self, work: impl FnOnce(&Player) -> Result<T> + Send + 'static) -> Result<T> {
        with_player(self.app.clone(), self.active.session, work).await
    }
}

impl Video for Picture {
    async fn look(&self) -> Result<View> {
        let live = self.active.channel.media_type == media_type::LIVESTREAM;
        let opened = self.active.opened.load(Ordering::Relaxed);
        self.with(move |player| {
            let whole = |name: &str| player.number(name).unwrap_or(-1.0) as i64;
            let idle = player.flag("idle-active") == Some(true);
            let at = Instant::now();
            Ok(View {
                at,
                position: player.number("time-pos").filter(|_| !idle),
                memory: get_buffer(player).map(|(_, range)| (range.start, range.end)),
                duration: player.number("duration").filter(|_| !live),
                seeking: player.flag("seeking") == Some(true),
                mark: (opened, whole("playlist-pos"), whole("aid")),
            })
        })
        .await
    }

    async fn pause(&self, on: bool) -> Result<()> {
        self.with(move |player| player.set("pause", if on { "yes" } else { "no" })).await
    }

    async fn prepare(&self) -> Result<()> {
        self.with(|player| {
            player.set("mute", "yes")?;
            // Files on this PC normally aren't kept in memory. They are from the next jump on.
            if get_buffer(player).is_none()
                && let Some(position) = player.number("time-pos")
            {
                player.set("cache", "yes")?;
                seek(player, position, "absolute+exact")?;
            }
            Ok(())
        })
        .await
    }

    async fn set_speed(&self, speed: f64) -> Result<()> {
        self.with(move |player| player.set("speed", &format!("{speed:.4}"))).await
    }

    async fn jump(&self, to: f64) -> Result<()> {
        self.with(move |player| seek(player, to, "absolute+exact")).await
    }

    async fn send_sound(&self, from: f64, target: String) -> Result<f64> {
        self.with(move |player| {
            // Asks which picture it will really begin with, as that has to be one that is stored whole.
            player.set("ab-loop-a", &from.to_string())?;
            let found = player.command("no-osd", &[json!("ab-loop-align-cache")]).map(|()| player.number("ab-loop-a"));
            player.set("ab-loop-a", "no")?;
            let first = found?.context("This moment isn't in memory")?;
            // How channels arrive. See matroska.rs
            let is_channel = player.text("file-format").is_some_and(|x| x == "mpegts" || x == "hls");
            let target = format!("{target}.{}", if is_channel { "ts" } else { "mkv" });
            // Without "async" this only returns at the end.
            player.command("async", &[json!("dump-cache"), json!(from.to_string()), json!("no"), json!(target)])?;
            Ok(first)
        })
        .await
    }

    async fn stop_sending(&self) -> Result<()> {
        self.with(stop_sending).await
    }

    fn tell_page(&self, news: &News) {
        _ = self.app.emit_to("main", EVENT, SessionNews { session: self.active.session, news });
    }
}

fn stop_sending(player: &Player) -> Result<()> {
    player.command("async", &[json!("dump-cache"), json!("0"), json!("no"), json!("")])
}
