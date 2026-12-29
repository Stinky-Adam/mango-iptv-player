//! Picture in Picture: a small window of its own that stays in front of everything, also when the app is minimised. The video
//! moves there while it plays (see video_area.rs), so the stream isn't opened again. Its buttons are in src/assets/pip.html,
//! and what they do is up to the app's own page.

use std::{
    path::PathBuf,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos,
    },
};

use crate::{app_dirs::project_dirs, log::log, video_area};

pub const LABEL: &str = "pip";
const FILE: &str = "pip.json";
const ACTION_EVENT: &str = "pip-action";
const MINIMIZED_EVENT: &str = "main-minimised";
const SHAPE: f64 = 16.0 / 9.0;
/// Before Windows' own scaling.
const NORMAL_WIDTH: f64 = 400.0;
const MIN_WIDTH: f64 = 240.0;
const GAP: f64 = 20.0;
/// Of the screen.
const MAX_SHARE: f64 = 0.8;

static MINIMIZED: AtomicBool = AtomicBool::new(false);
/// What the buttons show.
static STATE: Mutex<Value> = Mutex::new(Value::Null);

/// In pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: i32,
}

/// The part of a screen without the taskbar.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Screen {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f64,
}

fn get_height(width: i32) -> i32 {
    (f64::from(width) / SHAPE).round() as i32
}

impl Screen {
    fn limit(&self, width: f64) -> i32 {
        let most = f64::from(self.width).min(f64::from(self.height) * SHAPE) * MAX_SHARE;
        width.min(most).max(MIN_WIDTH * self.scale).round() as i32
    }

    /// The bottom right corner.
    fn get_normal(&self) -> Place {
        let width = self.limit(NORMAL_WIDTH * self.scale);
        let gap = (GAP * self.scale).round() as i32;
        Place {
            x: self.x + self.width - width - gap,
            y: self.y + self.height - get_height(width) - gap,
            width,
        }
    }

    fn has_middle(&self, place: &Place) -> bool {
        let (x, y) = (place.x + place.width / 2, place.y + get_height(place.width) / 2);
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    /// Entirely on this screen.
    fn fit(&self, place: Place) -> Place {
        let width = self.limit(f64::from(place.width));
        Place {
            x: place.x.min(self.x + self.width - width).max(self.x),
            y: place.y.min(self.y + self.height - get_height(width)).max(self.y),
            width,
        }
    }
}

/// Where it was the last time, unless that screen is gone.
fn choose_place(last: Option<Place>, screens: &[Screen], app_screen: Option<Screen>) -> Option<Place> {
    let last = last.and_then(|x| screens.iter().find(|s| s.has_middle(&x)).map(|s| s.fit(x)));
    last.or_else(|| app_screen.or(screens.first().copied()).map(|x| x.get_normal()))
}

fn to_screen(monitor: &tauri::Monitor) -> Screen {
    let area = monitor.work_area();
    Screen {
        x: area.position.x,
        y: area.position.y,
        width: area.size.width as i32,
        height: area.size.height as i32,
        scale: monitor.scale_factor(),
    }
}

/// Makes the window and moves the videos into it. Never call this from the main thread.
pub fn open(app: &AppHandle) -> Result<()> {
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let main = app.get_webview_window("main").context("no main window")?;
    // The same browser settings as the app's own window: they share one browser, which refuses anything else.
    let mut config = app.config().app.windows[0].clone();
    config.label = LABEL.to_string();
    config.url = WebviewUrl::App("assets/pip.html".into());
    config.title = "Picture in Picture".to_string();
    (config.min_width, config.min_height, config.center) = (None, None, false);
    (config.resizable, config.maximizable, config.minimizable) = (false, false, false);
    (config.decorations, config.shadow, config.zoom_hotkeys_enabled) = (false, false, false);
    (config.always_on_top, config.skip_taskbar) = (true, true);
    (config.visible, config.focus) = (false, false);
    let window = WebviewWindowBuilder::from_config(app, &config)?
        // Clicking it never takes the keyboard away from what the user is typing in.
        .focusable(false)
        .build()?;
    let opened = show(&window, &main).and_then(|()| video_area::move_to(app, Some(window.hwnd()?.0 as isize)));
    if opened.is_err() {
        _ = video_area::move_to(app, None);
        _ = window.destroy();
    }
    opened
}

fn show(window: &WebviewWindow, main: &WebviewWindow) -> Result<()> {
    let screens: Vec<_> = window.available_monitors()?.iter().map(to_screen).collect();
    let app_screen = main.current_monitor()?.map(|x| to_screen(&x));
    let place = choose_place(read(), &screens, app_screen).context("no screen")?;
    #[cfg(debug_assertions)]
    crate::dev_desktop::show_there(window)?;
    // The position first, as screens can differ in how large they show things.
    window.set_position(PhysicalPosition::new(place.x, place.y))?;
    window.set_size(PhysicalSize::new(place.width as u32, get_height(place.width) as u32))?;
    // Tauri's own `show` would also give it the focus.
    // SAFETY: a plain call on our own window.
    unsafe {
        SetWindowPos(
            window.hwnd()?.0 as HWND,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    Ok(())
}

/// Puts the videos back in the app and removes the window. Never call this from the main thread.
pub fn close(app: &AppHandle) -> Result<()> {
    // Always, as a window that disappears would take the videos with it.
    video_area::move_to(app, None)?;
    if let Some(window) = app.get_webview_window(LABEL) {
        if let Err(e) = save(&window) {
            log(format!("{:?}", e.context("Couldn't remember where Picture in Picture is")));
        }
        window.destroy()?;
    }
    *STATE.lock().unwrap_or_else(PoisonError::into_inner) = Value::Null;
    Ok(())
}

/// Resizes it by a corner, given whether that is on the right and at the bottom. The opposite one stays where it is.
pub fn resize(window: &WebviewWindow, width: f64, right: bool, bottom: bool) -> Result<()> {
    let screen = to_screen(&window.current_monitor()?.context("no screen")?);
    let (position, size) = (window.outer_position()?, window.outer_size()?);
    let width = screen.limit(width);
    let height = get_height(width);
    let x = if right { position.x } else { position.x + size.width as i32 - width };
    let y = if bottom { position.y } else { position.y + size.height as i32 - height };
    // All at once, or the opposite corner trembles.
    // SAFETY: a plain call on our own window.
    unsafe {
        SetWindowPos(window.hwnd()?.0 as HWND, std::ptr::null_mut(), x, y, width, height, SWP_NOACTIVATE | SWP_NOZORDER);
    }
    Ok(())
}

pub fn set_state(app: &AppHandle, state: Value) -> Result<()> {
    let script = format!("window.update?.({state})");
    *STATE.lock().unwrap_or_else(PoisonError::into_inner) = state;
    if let Some(window) = app.get_webview_window(LABEL) {
        window.eval(script)?;
    }
    Ok(())
}

pub fn get_state() -> Value {
    STATE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Tells the app's page which button was used.
pub fn act(app: &AppHandle, action: &str) -> Result<()> {
    app.emit_to("main", ACTION_EVENT, action)?;
    Ok(())
}

/// Tells the app's page when its window was minimised, or came back.
pub fn main_resized(window: &tauri::Window) {
    let minimized = window.is_minimized().unwrap_or(false);
    if MINIMIZED.swap(minimized, Ordering::SeqCst) != minimized {
        _ = window.emit_to("main", MINIMIZED_EVENT, minimized);
    }
}

fn save(window: &WebviewWindow) -> Result<()> {
    let position = window.outer_position()?;
    let place = Place { x: position.x, y: position.y, width: window.outer_size()?.width as i32 };
    std::fs::write(get_path()?, serde_json::to_string(&place)?)?;
    Ok(())
}

/// Nothing the first time, or if the file is damaged.
fn read() -> Option<Place> {
    serde_json::from_str(&std::fs::read_to_string(get_path().ok()?).ok()?).ok()
}

fn get_path() -> Result<PathBuf> {
    Ok(project_dirs()?.data_dir().join(FILE))
}

#[cfg(test)]
mod test_pip {
    use super::*;

    const LEFT: Screen = Screen { x: 0, y: 0, width: 1920, height: 1040, scale: 1.0 };
    const RIGHT: Screen = Screen { x: 1920, y: -5, width: 1920, height: 1040, scale: 1.0 };

    #[test]
    fn starts_in_the_corner_of_the_apps_screen() {
        let place = choose_place(None, &[LEFT, RIGHT], Some(RIGHT));
        assert_eq!(place, Some(Place { x: 3420, y: 790, width: 400 }));
        assert_eq!(choose_place(None, &[LEFT], None), Some(Place { x: 1500, y: 795, width: 400 }));
        assert_eq!(choose_place(None, &[], None), None);
    }

    #[test]
    fn goes_back_to_where_it_was() {
        let last = Place { x: 2000, y: 100, width: 640 };
        assert_eq!(choose_place(Some(last), &[LEFT, RIGHT], Some(LEFT)), Some(last));
        // That screen is no longer there.
        assert_eq!(choose_place(Some(last), &[LEFT], Some(LEFT)), Some(LEFT.get_normal()));
        // Partly off the screen.
        let place = choose_place(Some(Place { x: -50, y: 900, width: 400 }), &[LEFT], None);
        assert_eq!(place, Some(Place { x: 0, y: 815, width: 400 }));
    }

    #[test]
    fn has_a_sensible_size() {
        assert_eq!(LEFT.limit(10.0), 240);
        assert_eq!(LEFT.limit(5000.0), 1479);
        assert_eq!(Screen { scale: 1.5, ..LEFT }.limit(10.0), 360);
    }
}
