//! The Mac's version of video_area.rs: the part of the window that each video fills, a view of the Mac's own behind the page.
//! What draws in it is in video.rs.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc,
    },
    time::Duration,
};

use anyhow::{Context, Result};
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSColor, NSView, NSWindowOrderingMode};
use objc2_foundation::{NSNumber, NSObjectNSKeyValueCoding, NSPoint, NSRect, NSSize, ns_string};
use objc2_quartz_core::CATransaction;
use serde::Deserialize;
use tauri::{AppHandle, Manager};

use crate::{mac_video::Renderer, pip};

const WINDOW: &str = "main";
const MAIN_THREAD_TIMEOUT: Duration = Duration::from_secs(5);

/// The videos are in Picture in Picture's window instead of the app's own. Only the main thread changes that.
static IN_PIP: AtomicBool = AtomicBool::new(false);
static AREAS: Mutex<BTreeMap<&'static str, Video>> = Mutex::new(BTreeMap::new());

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

struct Video {
    /// Only the main thread may use it.
    view: MainOnly,
    area: Area,
    renderer: Arc<Renderer>,
}

struct MainOnly(Retained<NSView>);
// SAFETY: only the main thread gets to the view, and `destroy` lets go of it there.
unsafe impl Send for MainOnly {}

impl Area {
    /// Within a page of this size, in the Mac's points. On whole pixels, and rounded outwards so no gap is left between two.
    fn to_frame(self, page: NSRect, scale: f64, from_top: bool) -> NSRect {
        let span = |start: f64, size: f64, total: f64| {
            let from = (start.clamp(0.0, 1.0) * total * scale).floor() / scale;
            let to = ((start + size).clamp(0.0, 1.0) * total * scale).ceil() / scale;
            (from, (to - from).max(1.0 / scale))
        };
        let (x, width) = span(self.x, self.width, page.size.width);
        let (y, height) = span(self.y, self.height, page.size.height);
        // The Mac usually counts from the bottom.
        let y = if from_top { y } else { page.size.height - y - height };
        NSRect::new(NSPoint::new(page.origin.x + x, page.origin.y + y), NSSize::new(width, height))
    }
}

fn areas() -> MutexGuard<'static, BTreeMap<&'static str, Video>> {
    AREAS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn get_renderer(label: &str) -> Option<Arc<Renderer>> {
    areas().get(label).map(|x| x.renderer.clone())
}

/// The window that the videos are in.
fn current() -> &'static str {
    if IN_PIP.load(SeqCst) { pip::LABEL } else { WINDOW }
}

/// Gives the view of the page in this window. Never call this from the main thread itself.
pub fn on_main_thread<T: Send + 'static>(app: &AppHandle, label: &str, work: impl FnOnce(&NSView) -> T + Send + 'static) -> Result<T> {
    let (sender, receiver) = mpsc::channel();
    let window = app.get_webview_window(label).context("this window is gone")?;
    window.with_webview(move |page| {
        // SAFETY: Tauri gives the page's view, on the main thread.
        if let Some(page) = unsafe { page.inner().cast::<NSView>().as_ref() } {
            _ = sender.send(work(page));
        }
    })?;
    receiver.recv_timeout(MAIN_THREAD_TIMEOUT).context("The window did not respond")
}

/// Where a page has nothing to show. This is also how Tauri does that. Only call this on the main thread.
pub fn make_see_through(page: &NSView) {
    // SAFETY: every version of the Mac's web view has this setting.
    unsafe { page.setValue_forKey(Some(&NSNumber::new_bool(false)), ns_string!("drawsBackground")) };
}

/// Moves the videos to the window of Picture in Picture while they play, or back to the app's own.
pub fn move_to(app: &AppHandle, in_pip: bool) -> Result<()> {
    let label = if in_pip { pip::LABEL } else { WINDOW };
    on_main_thread(app, label, move |page| {
        IN_PIP.store(in_pip, SeqCst);
        arrange(page, true);
    })
}

pub fn create(app: &AppHandle, label: &'static str, area: Area) -> Result<i64> {
    let renderer = Renderer::new()?;
    on_main_thread(app, current(), move |page| {
        let main = MainThreadMarker::new().context("not the main thread")?;
        // SAFETY: called on the main thread, on the view that the page is in.
        let parent = unsafe { page.superview() }.context("the page isn't in a window")?;
        make_see_through(page);
        if !IN_PIP.load(SeqCst)
            && let Some(window) = page.window()
        {
            window.setBackgroundColor(Some(&NSColor::blackColor()));
        }
        let view = NSView::initWithFrame(NSView::alloc(main), page.frame());
        // In this order, as the view would otherwise make a layer of its own.
        view.setLayer(Some(&renderer.create_layer()));
        view.setWantsLayer(true);
        // Everything can stretch, so the Mac itself keeps it in place while the window is being resized.
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable
                | NSAutoresizingMaskOptions::ViewMinXMargin
                | NSAutoresizingMaskOptions::ViewMaxXMargin
                | NSAutoresizingMaskOptions::ViewMinYMargin
                | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(page));
        areas().insert(label, Video { view: MainOnly(view), area, renderer });
        arrange(page, true);
        Ok(0)
    })?
}

pub fn place(app: &AppHandle, changes: Vec<(&'static str, Area)>) -> Result<()> {
    on_main_thread(app, current(), move |page| {
        for (label, area) in changes {
            if let Some(video) = areas().get_mut(label) {
                video.area = area;
            }
        }
        arrange(page, true);
    })
}

/// Call once mpv has let go of it.
pub fn destroy(app: &AppHandle, label: &'static str) -> Result<()> {
    on_main_thread(app, WINDOW, move |_| {
        let removed = areas().remove(label);
        if let Some(video) = removed {
            video.view.0.removeFromSuperview();
        }
    })
}

/// Keeps the videos in place after the window was resized. Runs on the main thread.
pub fn window_resized(window: &tauri::Window) {
    if window.label() == current() {
        screen_changed(window.app_handle());
    }
}

/// Call this too when the pixels of the screen are another size. Runs on the main thread.
pub fn screen_changed(app: &AppHandle) {
    if areas().is_empty() {
        return;
    }
    if let Some(window) = app.get_webview_window(current()) {
        _ = window.with_webview(|page| {
            // SAFETY: as in `on_main_thread`.
            if let Some(page) = unsafe { page.inner().cast::<NSView>().as_ref() } {
                arrange(page, false);
            }
        });
    }
}

/// The same for Picture in Picture, which isn't a window that Tauri knows.
pub fn arrange_in_pip(page: &NSView) {
    if IN_PIP.load(SeqCst) {
        arrange(page, false);
    }
}

/// The part of the page that shows. Its view also goes on behind the window's title bar, but what is in it starts below that.
fn below_title_bar(frame: NSRect, title_bar: f64, from_top: bool) -> NSRect {
    let NSRect { mut origin, mut size } = frame;
    let title_bar = title_bar.clamp(0.0, size.height);
    size.height -= title_bar;
    if from_top {
        origin.y += title_bar;
    }
    NSRect::new(origin, size)
}

fn arrange(page: &NSView, order: bool) {
    let scale = page.window().map_or(1.0, |x| x.backingScaleFactor());
    // SAFETY: on the main thread.
    let Some(parent) = (unsafe { page.superview() }) else { return };
    let shown = below_title_bar(page.frame(), page.safeAreaInsets().top, parent.isFlipped());
    let areas = areas();
    let mut videos: Vec<_> = areas.values().collect();
    // Each goes right behind the page, so the front one has to go last.
    videos.sort_by_key(|x| x.area.front);
    // At once, instead of gliding there.
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    for Video { view: MainOnly(view), area, .. } in &videos {
        // SAFETY: on the main thread.
        let elsewhere = unsafe { view.superview() }.is_none_or(|x| x != parent);
        if elsewhere || (order && videos.len() > 1) {
            parent.addSubview_positioned_relativeTo(view, NSWindowOrderingMode::Below, Some(page));
        }
        view.setFrame(area.to_frame(shown, scale, parent.isFlipped()));
        if let Some(layer) = view.layer() {
            layer.setContentsScale(scale);
        }
    }
    CATransaction::commit();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(area: [f64; 4], from_top: bool) -> [f64; 4] {
        let [x, y, width, height] = area;
        let page = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1001.0, 601.0));
        let NSRect { origin, size } = Area { x, y, width, height, front: false }.to_frame(page, 2.0, from_top);
        [origin.x, origin.y, size.width, size.height]
    }

    #[test]
    fn counts_from_the_bottom() {
        assert_eq!(frame([0.0, 0.0, 1.0, 1.0], false), [0.0, 0.0, 1001.0, 601.0]);
        assert_eq!(frame([0.0, 0.0, 1.0, 0.5], false), [0.0, 300.5, 1001.0, 300.5]);
        assert_eq!(frame([0.0, 0.0, 1.0, 0.5], true), [0.0, 0.0, 1001.0, 300.5]);
    }

    #[test]
    fn stays_below_the_title_bar() {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1000.0, 800.0));
        let get = |title_bar, from_top| {
            let NSRect { origin, size } = below_title_bar(frame, title_bar, from_top);
            [origin.y, size.height]
        };
        assert_eq!(get(32.0, false), [0.0, 768.0]);
        assert_eq!(get(32.0, true), [32.0, 768.0]);
        assert_eq!(get(0.0, false), [0.0, 800.0]);
    }

    #[test]
    fn two_videos_next_to_each_other_leave_no_gap() {
        for split in [0.15, 0.333, 0.5, 0.7001] {
            let [_, _, first, _] = frame([0.0, 0.0, split, 1.0], false);
            let [second, _, width, _] = frame([split, 0.0, 1.0 - split, 1.0], false);
            assert!(second <= first && first - second <= 0.5, "{split}");
            assert_eq!(second + width, 1001.0);
        }
    }
}
