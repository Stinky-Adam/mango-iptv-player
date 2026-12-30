//! Plays the sound of the video in the window on a Chromecast, and keeps the picture in step with it.
//!
//! Speakers begin seconds later than they are asked to, and can't be hurried. So the picture waits for the
//! speaker, never the other way round: the speaker tells which moment it's playing.

// Only Windows uses all of it.
#[cfg_attr(not(windows), allow(dead_code))]
mod find;
mod keeper;
mod matroska;
mod picture;
mod protocol;
pub mod sound;
#[cfg(test)]
mod test_speaker;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use anyhow::{Result, bail};
use tauri::AppHandle;
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

pub use find::{Speaker, find, from_address};

use crate::embedded;
use keeper::Keeper;
use picture::Picture;

/// Only one at a time.
static CAST: StdMutex<Option<Arc<Cast>>> = StdMutex::new(None);
/// Held until the speaker has been told to stop.
static TURN: Mutex<()> = Mutex::const_new(());

/// Seconds that the sound may be moved by hand.
const MAX_SHIFT: f64 = 5.0;

struct Cast {
    session: u32,
    token: CancellationToken,
    commands: mpsc::UnboundedSender<Command>,
    /// By the viewer, not because the picture waits for the speaker.
    paused: AtomicBool,
}

/// Matches `SpeakerChange` in speaker.service.ts
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(tag = "name", content = "value", rename_all = "lowercase")]
pub enum Command {
    Pause(bool),
    /// From 0 to 100.
    Volume(f64),
    Mute(bool),
    /// Seconds that the sound should be later.
    Shift(f64),
}

fn get() -> Option<Arc<Cast>> {
    CAST.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn get_for(session: u32) -> Option<Arc<Cast>> {
    get().filter(|x| x.session == session && !x.token.is_cancelled())
}

/// Whether the viewer paused it. None when the sound of this video isn't on a speaker.
pub fn is_paused(session: u32) -> Option<bool> {
    get_for(session).map(|x| x.paused.load(Ordering::Relaxed))
}

pub fn is_casting(session: u32) -> bool {
    get_for(session).is_some()
}

/// False when there is no speaker to tell.
pub fn tell(session: u32, command: Command) -> bool {
    let Some(cast) = get_for(session) else {
        return false;
    };
    if let Command::Pause(on) = command {
        cast.paused.store(on, Ordering::Relaxed);
    }
    cast.commands.send(command).is_ok()
}

pub fn stop() {
    if let Some(cast) = get() {
        cast.token.cancel();
    }
}

/// Resolves when no speaker is in use anymore.
pub async fn wait_until_stopped() {
    drop(TURN.lock().await);
}

/// Resolves when the sound is back on this PC. An error says in plain words why that wasn't on purpose.
pub async fn cast(app: AppHandle, session: u32, speaker: Speaker, title: String, shift: f64) -> Result<()> {
    let active = embedded::find(session)?;
    if active.is_recording_from_memory() {
        // The player can only send its memory to one place at a time.
        bail!("Stop the recording first. Once the sound is on the speaker, you can record again");
    }
    stop();
    let _turn = TURN.lock().await;
    let (commands, received) = mpsc::unbounded_channel();
    let cast = Arc::new(Cast {
        session,
        token: active.token.child_token(),
        commands,
        paused: AtomicBool::new(false),
    });
    *CAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(cast.clone());
    let result = run(app, active, cast.clone(), received, speaker, title, shift).await;
    // Also when it ended by itself.
    let on_purpose = cast.token.is_cancelled();
    cast.token.cancel();
    let mut current = CAST.lock().unwrap_or_else(PoisonError::into_inner);
    if current.as_ref().is_some_and(|x| Arc::ptr_eq(x, &cast)) {
        *current = None;
    }
    if on_purpose { Ok(()) } else { result }
}

async fn run(
    app: AppHandle,
    active: Arc<embedded::Active>,
    cast: Arc<Cast>,
    commands: mpsc::UnboundedReceiver<Command>,
    speaker: Speaker,
    title: String,
    shift: f64,
) -> Result<()> {
    let picture = Picture::new(app, active);
    let mut keeper = tokio::select! {
        _ = cast.token.cancelled() => return Ok(()),
        keeper = Keeper::connect(picture, cast.clone(), commands, speaker, title, shift) => keeper?,
    };
    let result = tokio::select! {
        _ = cast.token.cancelled() => Ok(()),
        result = keeper.keep() => result,
    };
    keeper.end().await;
    result
}
