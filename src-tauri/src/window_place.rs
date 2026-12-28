//! Opens the window where it was, and as large as it was, the last time.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

use crate::{app_dirs::project_dirs, log};

const FILE: &str = "window.json";
/// Moving and resizing sends many events. Only where the window ends up matters.
const SETTLED_AFTER: Duration = Duration::from_millis(800);
/// This much of the title bar has to be on a screen, so the window can be dragged.
const GRIP_WIDTH: i32 = 120;
const GRIP_HEIGHT: i32 = 24;
/// Where the window goes on a screen that it was only ever maximised on.
const INSET: i32 = 60;
/// The same as in tauri.conf.json
const NORMAL_SIZE: (u32, u32) = (1280, 800);

static CHANGES: AtomicU64 = AtomicU64::new(0);

/// In pixels. For a maximised window, `x` to `height` are what it goes back to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

#[derive(Debug, Clone, Copy)]
struct Screen {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Screen {
    fn has_title_bar(&self, place: &Place) -> bool {
        let shown = |start: i32, length: i32, from: i32, size: u32| {
            (start + length).min(from + size as i32) - start.max(from)
        };
        shown(place.x, place.width as i32, self.x, self.width) >= GRIP_WIDTH
            && shown(place.y, 2 * GRIP_HEIGHT, self.y, self.height) >= GRIP_HEIGHT
    }
}

/// Call before the window is shown.
pub fn restore(app: &AppHandle) -> Result<()> {
    let window = get_window(app)?;
    #[cfg(all(debug_assertions, windows))]
    let shown = crate::dev_desktop::show_there(&window)?;
    #[cfg(not(all(debug_assertions, windows)))]
    let shown = false;
    if let Err(e) = move_to_last(&window) {
        log::log(format!("Couldn't put the window back: {e:?}"));
    }
    if !shown {
        window.show()?;
    }
    Ok(())
}

pub fn window_event(app: &AppHandle, event: &WindowEvent) {
    match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            let change = CHANGES.fetch_add(1, Ordering::Relaxed) + 1;
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SETTLED_AFTER).await;
                if CHANGES.load(Ordering::Relaxed) == change {
                    save(&app);
                }
            });
        }
        WindowEvent::CloseRequested { .. } => save(app),
        _ => {}
    }
}

pub fn save(app: &AppHandle) {
    if let Err(e) = try_save(app) {
        log::log(format!("Couldn't remember where the window is: {e:?}"));
    }
}

fn try_save(app: &AppHandle) -> Result<()> {
    let window = get_window(app)?;
    if !window.is_visible()? || window.is_minimized()? || window.is_fullscreen()? {
        return Ok(());
    }
    let last = read();
    let place = if window.is_maximized()? {
        let screen = window.current_monitor()?.map(|x| to_screen(&x));
        maximize(last, screen.context("no screen")?)
    } else {
        let PhysicalPosition { x, y } = window.outer_position()?;
        let PhysicalSize { width, height } = window.inner_size()?;
        Place { x, y, width, height, maximized: false }
    };
    if Some(place) != last {
        std::fs::write(get_path()?, serde_json::to_string(&place)?)?;
    }
    Ok(())
}

fn move_to_last(window: &WebviewWindow) -> Result<()> {
    let Some(last) = read() else {
        return Ok(());
    };
    let screens: Vec<_> = window.available_monitors()?.iter().map(to_screen).collect();
    let screen = screens.iter().find(|x| x.has_title_bar(&last));
    // The position first, as screens can differ in how large they show things.
    if screen.is_some() {
        window.set_position(PhysicalPosition::new(last.x, last.y))?;
    }
    if let Some(screen) = screen.or(screens.first()) {
        window.set_size(PhysicalSize::new(
            last.width.min(screen.width),
            last.height.min(screen.height),
        ))?;
    }
    if screen.is_none() {
        window.center()?;
    }
    if last.maximized {
        window.maximize()?;
    }
    Ok(())
}

/// Keeps what the window goes back to, unless that is on another screen.
fn maximize(last: Option<Place>, screen: Screen) -> Place {
    if let Some(last) = last.filter(|x| screen.has_title_bar(x)) {
        return Place { maximized: true, ..last };
    }
    let (width, height) = last.map_or(NORMAL_SIZE, |x| (x.width, x.height));
    Place { x: screen.x + INSET, y: screen.y + INSET, width, height, maximized: true }
}

fn to_screen(monitor: &tauri::Monitor) -> Screen {
    let area = monitor.work_area();
    Screen {
        x: area.position.x,
        y: area.position.y,
        width: area.size.width,
        height: area.size.height,
    }
}

fn get_window(app: &AppHandle) -> Result<WebviewWindow> {
    app.get_webview_window("main").context("no main window")
}

/// Nothing the first time, or if the file is damaged.
fn read() -> Option<Place> {
    serde_json::from_str(&std::fs::read_to_string(get_path().ok()?).ok()?).ok()
}

fn get_path() -> Result<PathBuf> {
    let folder = project_dirs()?.data_dir().to_path_buf();
    std::fs::create_dir_all(&folder)?;
    Ok(folder.join(FILE))
}

#[cfg(test)]
mod test_window_place {
    use super::*;

    const LEFT: Screen = Screen { x: 0, y: 0, width: 1920, height: 1040 };
    const RIGHT: Screen = Screen { x: 1920, y: -5, width: 1920, height: 1040 };

    fn at(x: i32, y: i32) -> Place {
        Place { x, y, width: 1280, height: 800, maximized: false }
    }

    #[test]
    fn needs_a_title_bar_that_can_be_reached() {
        assert!(LEFT.has_title_bar(&at(-8, 0)));
        assert!(LEFT.has_title_bar(&at(1700, 900)));
        assert!(!LEFT.has_title_bar(&at(1850, 100)));
        assert!(!LEFT.has_title_bar(&at(100, 1030)));
        assert!(!LEFT.has_title_bar(&at(100, -200)));
        // On a second screen that is no longer there
        assert!(RIGHT.has_title_bar(&at(2500, 100)));
        assert!(!LEFT.has_title_bar(&at(2500, 100)));
    }

    #[test]
    fn remembers_the_screen_it_was_maximised_on() {
        let kept = maximize(Some(at(100, 50)), LEFT);
        assert_eq!(kept, Place { maximized: true, ..at(100, 50) });
        let moved = maximize(Some(at(100, 50)), RIGHT);
        assert_eq!((moved.x, moved.y, moved.width), (1980, 55, 1280));
        // Maximised before it was ever moved
        let first = maximize(None, RIGHT);
        assert_eq!((first.x, first.width, first.maximized), (1980, 1280, true));
    }
}
