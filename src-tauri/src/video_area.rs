//! The part of the window that each video fills: a plain native window behind the web page,
//! which mpv draws into.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, CreateWindowExW, DeferWindowPos, DestroyWindow, EndDeferWindowPos,
    GetClientRect, HWND_BOTTOM, SWP_NOACTIVATE, SetParent, WS_CHILD, WS_CLIPCHILDREN, WS_DISABLED,
    WS_EX_NOPARENTNOTIFY, WS_VISIBLE,
};

const WINDOW: &str = "main";
/// Windows' name for a plain black box.
const SS_BLACKRECT: u32 = 4;
const MAIN_THREAD_TIMEOUT: Duration = Duration::from_secs(5);

/// The window the videos are in when that isn't the app's own: Picture in Picture.
static OTHER_WINDOW: AtomicIsize = AtomicIsize::new(0);
static AREAS: Mutex<BTreeMap<&'static str, (isize, Area)>> = Mutex::new(BTreeMap::new());

/// Position and size as fractions of the window, so it keeps its place when that is resized.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// Lies on top of the other video.
    front: bool,
}

impl Area {
    /// Left, top, width and height in pixels. Rounded outwards, so no gap is left between two.
    fn to_pixels(self, width: i32, height: i32) -> (i32, i32, i32, i32) {
        let span = |start: f64, size: f64, total: i32| {
            let total = f64::from(total);
            let from = (start.clamp(0.0, 1.0) * total).floor();
            let to = ((start + size).clamp(0.0, 1.0) * total).ceil();
            (from as i32, (to - from).max(1.0) as i32)
        };
        let (x, w) = span(self.x, self.width, width);
        let (y, h) = span(self.y, self.height, height);
        (x, y, w, h)
    }
}

fn areas() -> MutexGuard<'static, BTreeMap<&'static str, (isize, Area)>> {
    AREAS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Windows only lets the main thread manage these. Never call this from the main thread itself.
fn on_main_thread<T: Send + 'static>(
    app: &AppHandle,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    let (sender, receiver) = mpsc::channel();
    app.run_on_main_thread(move || _ = sender.send(work()))?;
    receiver
        .recv_timeout(MAIN_THREAD_TIMEOUT)
        .context("The window did not respond")
}

fn main_window(app: &AppHandle) -> Result<isize> {
    let window = app.get_webview_window(WINDOW).context("no main window")?;
    Ok(window.hwnd()?.0 as isize)
}

/// The window the videos are in. Only the main thread changes that.
fn current(main: isize) -> isize {
    match OTHER_WINDOW.load(Ordering::SeqCst) {
        0 => main,
        other => other,
    }
}

/// Moves the videos to another window while they play, or back to the app's own.
pub fn move_to(app: &AppHandle, window: Option<isize>) -> Result<()> {
    let main = main_window(app)?;
    on_main_thread(app, move || {
        OTHER_WINDOW.store(window.unwrap_or(0), Ordering::SeqCst);
        let parent = current(main);
        for (handle, _) in areas().values() {
            // SAFETY: both exist, as only this thread destroys them.
            unsafe { SetParent(*handle as HWND, parent as HWND) };
        }
        arrange(parent);
    })
}

/// Returns the native window for mpv to draw into.
pub fn create(app: &AppHandle, label: &'static str, area: Area) -> Result<i64> {
    let main = main_window(app)?;
    let handle = on_main_thread(app, move || {
        let parent = current(main);
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // No WS_CLIPSIBLINGS: the page lies on top, so Windows would clip all of the video away.
        // SAFETY: the class name is null-terminated and the parent outlives its children.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                class.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_VISIBLE | WS_DISABLED | WS_CLIPCHILDREN | SS_BLACKRECT,
                0,
                0,
                1,
                1,
                parent as HWND,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        } as isize;
        if handle != 0 {
            areas().insert(label, (handle, area));
            arrange(parent);
        }
        handle
    })?;
    if handle == 0 {
        bail!("Failed to make room for the video");
    }
    Ok(handle as i64)
}

pub fn place(app: &AppHandle, changes: Vec<(&'static str, Area)>) -> Result<()> {
    let main = main_window(app)?;
    on_main_thread(app, move || {
        for (label, area) in changes {
            if let Some((_, place)) = areas().get_mut(label) {
                *place = area;
            }
        }
        arrange(current(main));
    })
}

/// Call once mpv has let go of it.
pub fn destroy(app: &AppHandle, label: &'static str) -> Result<()> {
    on_main_thread(app, move || {
        let removed = areas().remove(label);
        if let Some((handle, _)) = removed {
            // SAFETY: created on this thread and only destroyed here.
            unsafe { DestroyWindow(handle as HWND) };
        }
    })
}

/// Keeps the videos in place after the window was resized. Runs on the main thread.
pub fn window_resized(window: &tauri::Window) {
    if let Ok(handle) = window.hwnd().map(|x| x.0 as isize)
        && current(handle) == handle
    {
        arrange(handle);
    }
}

fn arrange(parent: isize) {
    let mut areas: Vec<(isize, Area)> = areas().values().copied().collect();
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: plain calls on windows that exist, as only this thread destroys them.
    unsafe {
        // Empty while minimised.
        if GetClientRect(parent as HWND, &mut client) == 0 || client.right < 1 || client.bottom < 1
        {
            return;
        }
        // Each goes to the very bottom, below the page, so the front one has to go first.
        areas.sort_by_key(|(_, area)| !area.front);
        // Moved together, so two videos never overlap or leave a gap while being resized.
        let mut batch = BeginDeferWindowPos(areas.len() as i32);
        for (handle, area) in areas {
            let (x, y, width, height) = area.to_pixels(client.right, client.bottom);
            batch = DeferWindowPos(
                batch,
                handle as HWND,
                HWND_BOTTOM,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE,
            );
            if batch.is_null() {
                return;
            }
        }
        EndDeferWindowPos(batch);
    }
}

#[cfg(test)]
mod tests {
    use super::Area;

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
            front: false,
        }
    }

    #[test]
    fn two_videos_next_to_each_other_leave_no_gap() {
        for split in [0.15, 0.333, 0.5, 0.7001] {
            let (_, _, first, _) = area(0.0, 0.0, split, 1.0).to_pixels(1283, 721);
            let (second, _, width, height) = area(split, 0.0, 1.0 - split, 1.0).to_pixels(1283, 721);
            assert!(second <= first && first - second <= 1, "{split}");
            assert_eq!((second + width, height), (1283, 721));
        }
    }

    #[test]
    fn stays_inside_the_window() {
        assert_eq!(area(-1.0, 0.5, 9.0, 9.0).to_pixels(100, 100), (0, 50, 100, 50));
        assert_eq!(area(1.0, 1.0, 0.0, 0.0).to_pixels(100, 100), (100, 100, 1, 1));
    }
}
