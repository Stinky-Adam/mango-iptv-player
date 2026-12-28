//! Opens folders in File Explorer, in front of the app. Windows otherwise often leaves a new window behind the one that is
//! in use, where nobody sees it.

use std::{
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId, HWND_NOTOPMOST,
        HWND_TOPMOST, IsIconic, IsWindowVisible, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
        SetWindowPos, ShowWindow,
    },
};

/// What Windows calls the windows of File Explorer.
const EXPLORER: &str = "CabinetWClass\0";
/// Starting it can take a while on a slow disk.
const WAIT_FOR_WINDOW: Duration = Duration::from_secs(8);
/// A folder that was open already may only get the focus, without a new window.
const WAIT_FOR_NEW: Duration = Duration::from_millis(2500);
const LOOK_EVERY: Duration = Duration::from_millis(60);

/// "Stay on top" is paused, as the folder would be behind the app. Until the app is used again.
static PAUSED_ON_TOP: AtomicBool = AtomicBool::new(false);

pub fn open_folder(app: &AppHandle, folder: &Path) -> Result<()> {
    let folder = folder.display();
    open(app, format!("\"{folder}\"")).with_context(|| format!("{folder} can't be opened"))
}

/// Opens the folder that a file is in, with that file selected.
pub fn show_file(app: &AppHandle, file: &Path) -> Result<()> {
    open(app, format!("/select,\"{}\"", file.display())).context("The folder can't be opened")
}

/// Explorer only understands quotes around the path alone. A name can't contain any.
fn open(app: &AppHandle, argument: String) -> Result<()> {
    let before = find_windows();
    // SAFETY: only says that others may come to the front too.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    Command::new("explorer.exe").raw_arg(argument).spawn()?;
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(window) = wait_for_window(&before) {
            bring_to_front(&app, window);
        }
    });
    Ok(())
}

fn find_windows() -> Vec<isize> {
    let class: Vec<u16> = EXPLORER.encode_utf16().collect();
    let mut found = Vec::new();
    let mut last: HWND = null_mut();
    loop {
        // SAFETY: the name ends with a zero. A window that is gone by now only ends the search.
        last = unsafe { FindWindowExW(null_mut(), last, class.as_ptr(), std::ptr::null()) };
        if last.is_null() || found.contains(&(last as isize)) {
            return found;
        }
        // SAFETY: plain call on a handle, which may be gone.
        if unsafe { IsWindowVisible(last) } != 0 {
            found.push(last as isize);
        }
    }
}

/// The new one, or else the one that got the focus.
fn wait_for_window(before: &[isize]) -> Option<isize> {
    let started = Instant::now();
    while started.elapsed() < WAIT_FOR_WINDOW {
        sleep(LOOK_EVERY);
        let now = find_windows();
        if let Some(new) = now.iter().find(|x| !before.contains(x)) {
            return Some(*new);
        }
        // SAFETY: plain call.
        let used = unsafe { GetForegroundWindow() } as isize;
        if started.elapsed() > WAIT_FOR_NEW && now.contains(&used) {
            return Some(used);
        }
    }
    None
}

fn bring_to_front(app: &AppHandle, folder: isize) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_always_on_top().unwrap_or(false) && window.set_always_on_top(false).is_ok() {
        PAUSED_ON_TOP.store(true, Relaxed);
    }
    let handle = folder as HWND;
    // SAFETY: plain calls on a handle, which may be gone.
    unsafe {
        if IsIconic(handle) != 0 {
            ShowWindow(handle, SW_RESTORE);
        }
        // Above everything for a moment, and then an ordinary window again, but in front. This always works.
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        SetWindowPos(handle, HWND_TOPMOST, 0, 0, 0, 0, flags);
        SetWindowPos(handle, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
        // Only when the app itself has the focus, so it's never taken from something else.
        if is_ours(GetForegroundWindow(), &window) {
            SetForegroundWindow(handle);
        }
    }
}

fn is_ours(handle: HWND, window: &WebviewWindow) -> bool {
    let mut process = 0;
    // SAFETY: only writes to `process`.
    unsafe { GetWindowThreadProcessId(handle, &mut process) };
    process == std::process::id() || window.hwnd().is_ok_and(|x| x.0 as HWND == handle)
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
