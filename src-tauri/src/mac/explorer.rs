//! The Mac's version of explorer.rs: opens folders in the Finder, which comes to the front by itself.

use std::{
    ffi::OsStr,
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

use anyhow::{Context, Result, bail};
use tauri::{AppHandle, Manager, WindowEvent};

/// "Stay on top" is paused, as the folder would be behind the app. Until the app is used again.
static PAUSED_ON_TOP: AtomicBool = AtomicBool::new(false);

pub fn open_folder(app: &AppHandle, folder: &Path) -> Result<()> {
    // Of a folder whose name ends in .app, for example, this shows what is in it instead of starting it.
    open(app, &["-a".as_ref(), "Finder".as_ref(), folder.as_os_str()])
        .with_context(|| format!("{} can't be opened", folder.display()))
}

/// Opens the folder that a file is in, with that file selected.
pub fn show_file(app: &AppHandle, file: &Path) -> Result<()> {
    open(app, &["-R".as_ref(), file.as_os_str()]).context("The folder can't be opened")
}

fn open(app: &AppHandle, arguments: &[&OsStr]) -> Result<()> {
    let result = Command::new("/usr/bin/open").args(arguments).output()?;
    if !result.status.success() {
        bail!("the Finder refused");
    }
    if let Some(window) = app.get_webview_window("main")
        && window.is_always_on_top().unwrap_or(false)
        && window.set_always_on_top(false).is_ok()
    {
        PAUSED_ON_TOP.store(true, Relaxed);
    }
    Ok(())
}

/// Stays on top again once the app is used.
pub fn window_event(window: &tauri::Window, event: &WindowEvent) {
    if matches!(event, WindowEvent::Focused(true)) && PAUSED_ON_TOP.swap(false, Relaxed) {
        _ = window.set_always_on_top(true);
    }
}

/// Call when the user chooses it, so an earlier choice doesn't come back.
pub fn forget_on_top() {
    PAUSED_ON_TOP.store(false, Relaxed);
}
