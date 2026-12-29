//! Voice search. Windows or macOS itself turns speech into text, on this computer: nothing that is said goes online. It knows
//! ordinary language, but not the names in a playlist, so what it heard is compared with those afterwards.

// Linux doesn't use it.
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod names;
#[cfg(any(target_os = "windows", target_os = "macos"))]
#[cfg_attr(target_os = "macos", path = "../mac/recognizer.rs")]
mod recognizer;
#[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
mod test_voice;

use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Result;
use serde::Serialize;

/// Goes up with every start and stop, so that whatever was listening knows it's over.
static TURN: AtomicU32 = AtomicU32::new(0);

/// While somebody speaks.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum News {
    /// The microphone is on.
    Listening,
    /// Everything so far. Earlier words can still change.
    Words { text: String },
    /// How loud it is, up to 100.
    Level { level: u32 },
}

/// How it ended.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Heard {
    Search { text: String },
    /// Nobody spoke, or it was stopped before that.
    Nothing,
    /// On a Mac, also when the user didn't allow it.
    NoMicrophone,
    /// There is no speech recognition for any language.
    NotInstalled,
}

pub fn stop() {
    TURN.fetch_add(1, Ordering::SeqCst);
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn listen(media_types: &[u8], with_guide: bool, tell: impl Fn(News)) -> Result<Heard> {
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    // Reading the names takes a moment, and nobody has to wait for that before speaking.
    let media_types = media_types.to_vec();
    let names = std::thread::spawn(move || names::Names::load(&media_types, with_guide));
    let input = recognizer::Input::get();
    recognizer::listen(&input, names, || TURN.load(Ordering::SeqCst) != turn, tell)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn listen(_: &[u8], _: bool, _: impl Fn(News)) -> Result<Heard> {
    Ok(Heard::NotInstalled)
}
