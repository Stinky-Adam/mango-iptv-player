//! The Mac's version of pip.rs: Picture in Picture, a small window that stays in front of everything, also when the app is minimised
//! or another program is full screen. The video moves there while it plays (see video_area.rs), so the stream isn't opened again.
//!
//! Only a panel of the Mac's own can lie over a full screen program, and be clicked without the app coming forward. Tauri can't make
//! one, so its window stays hidden, and the page in it (src/assets/pip.html) goes to our panel.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    ptr::NonNull,
    sync::{Mutex, MutexGuard, PoisonError, mpsc},
    time::Duration,
};

use anyhow::{Context, Result};
use block2::RcBlock;
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSEvent, NSEventMask, NSEventType, NSFloatingWindowLevel, NSPanel,
    NSScreen, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowDidChangeBackingPropertiesNotification, NSWindowDidDeminiaturizeNotification, NSWindowStyleMask,
    NSWindowWillMiniaturizeNotification,
};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::CGEvent;
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName, NSPoint, NSRect, NSSize};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{app_dirs::project_dirs, log::log, video_area, vpn};

pub const LABEL: &str = "pip";
const MAIN: &str = "main";
const FILE: &str = "pip.json";
const ACTION_EVENT: &str = "pip-action";
const MINIMIZED_EVENT: &str = "main-minimised";
const SHAPE: f64 = 16.0 / 9.0;
/// In the Mac's points.
const NORMAL_WIDTH: f64 = 400.0;
const MIN_WIDTH: f64 = 240.0;
const GAP: f64 = 20.0;
/// Matches `.on-mac` in pip.html
const ROUND: f64 = 10.0;
/// Of the screen.
const MAX_SHARE: f64 = 0.8;
const MAIN_THREAD_TIMEOUT: Duration = Duration::from_secs(5);

/// What the buttons show.
static STATE: Mutex<Value> = Mutex::new(Value::Null);
static PANEL: Mutex<Option<MainOnly>> = Mutex::new(None);

define_class!(
    // SAFETY: nothing special is needed of a class below this one, and it does nothing when it goes.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "MangoPipPanel"]
    struct Panel;

    impl Panel {
        /// It never gets the keyboard, but a page that hears that ignores a mouse without a button down, so its buttons stayed away.
        #[unsafe(method(isKeyWindow))]
        fn is_key(&self) -> bool {
            true
        }
    }
);

struct MainOnly(Retained<Panel>);
// SAFETY: only the main thread uses it, and lets go of it.
unsafe impl Send for MainOnly {}

/// The Mac counts from the bottom left, so `y` is the bottom edge.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Place {
    x: f64,
    y: f64,
    width: f64,
}

/// The part of a screen without the menu bar and the Dock.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Screen {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn get_height(width: f64) -> f64 {
    (width / SHAPE).round()
}

impl Place {
    fn to_frame(self) -> NSRect {
        NSRect::new(NSPoint::new(self.x, self.y), NSSize::new(self.width, get_height(self.width)))
    }
}

impl Screen {
    fn of(screen: &NSScreen) -> Self {
        let NSRect { origin, size } = screen.visibleFrame();
        Self { x: origin.x, y: origin.y, width: size.width, height: size.height }
    }

    fn limit(&self, width: f64) -> f64 {
        width.min(self.width.min(self.height * SHAPE) * MAX_SHARE).max(MIN_WIDTH).round()
    }

    /// The bottom right corner.
    fn get_normal(&self) -> Place {
        let width = self.limit(NORMAL_WIDTH);
        Place { x: self.x + self.width - width - GAP, y: self.y + GAP, width }
    }

    fn has_middle(&self, place: &Place) -> bool {
        let (x, y) = (place.x + place.width / 2.0, place.y + get_height(place.width) / 2.0);
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    /// Entirely on this screen.
    fn fit(&self, place: Place) -> Place {
        let width = self.limit(place.width);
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

fn panel() -> MutexGuard<'static, Option<MainOnly>> {
    PANEL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Never call this from the main thread itself.
fn on_main_thread<T: Send + 'static>(app: &AppHandle, work: impl FnOnce(MainThreadMarker) -> T + Send + 'static) -> Result<T> {
    let (sender, receiver) = mpsc::channel();
    app.run_on_main_thread(move || {
        if let Some(main) = MainThreadMarker::new() {
            _ = sender.send(work(main));
        }
    })?;
    receiver.recv_timeout(MAIN_THREAD_TIMEOUT).context("The window did not respond")
}

/// Makes the window and moves the videos into it. Never call this from the main thread.
pub fn open(app: &AppHandle) -> Result<()> {
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let mut config = app.config().app.windows[0].clone();
    config.label = LABEL.to_string();
    config.url = WebviewUrl::App("assets/pip.html".into());
    config.title = "Picture in Picture".to_string();
    (config.min_width, config.min_height, config.center) = (None, None, false);
    (config.resizable, config.maximizable, config.minimizable) = (false, false, false);
    (config.decorations, config.shadow, config.zoom_hotkeys_enabled) = (false, false, false);
    (config.visible, config.focus) = (false, false);
    // One click is enough, also when another program is in use.
    config.accept_first_mouse = true;
    let window = WebviewWindowBuilder::from_config(app, &config)?.focusable(false).proxy_url(vpn::get_page_proxy()?).build()?;
    let opened = show(app).and_then(|()| video_area::move_to(app, true));
    if opened.is_err() {
        _ = video_area::move_to(app, false);
        _ = remove_panel(app);
        _ = window.destroy();
    }
    opened
}

fn show(app: &AppHandle) -> Result<()> {
    let app_window = app.get_webview_window(MAIN).context("no main window")?;
    let (sender, receiver) = mpsc::channel();
    app_window.with_webview(move |page| {
        // SAFETY: Tauri gives the page's view, on the main thread.
        let screen = unsafe { page.inner().cast::<NSView>().as_ref() }.and_then(|x| x.window()?.screen()).map(|x| Screen::of(&x));
        _ = sender.send(screen);
    })?;
    let app_screen = receiver.recv_timeout(MAIN_THREAD_TIMEOUT).context("The window did not respond")?;
    video_area::on_main_thread(app, LABEL, move |page| {
        let main = MainThreadMarker::new().context("not the main thread")?;
        let screens: Vec<_> = NSScreen::screens(main).iter().map(|x| Screen::of(&x)).collect();
        let place = choose_place(read(), &screens, app_screen).context("no screen")?;
        let new = make_panel(main, place.to_frame())?;
        put_page_in(page, &new)?;
        // Without the keyboard, and without bringing the app forward.
        new.orderFrontRegardless();
        *panel() = Some(MainOnly(new));
        Ok(())
    })?
}

fn make_panel(main: MainThreadMarker, frame: NSRect) -> Result<Retained<Panel>> {
    // SAFETY: the ordinary way to make one.
    let panel: Retained<Panel> = unsafe {
        msg_send![
            super(Panel::alloc(main).set_ivars(())),
            initWithContentRect: frame,
            styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    // SAFETY: Rust lets go of it, so the Mac shouldn't do that too.
    unsafe { panel.setReleasedWhenClosed(false) };
    // In front of the app itself too, when that has to stay on top.
    panel.setLevel(NSFloatingWindowLevel + 1);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    // It stays when another program is used, and when the app is hidden.
    panel.setHidesOnDeactivate(false);
    panel.setCanHide(false);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    let content = panel.contentView().context("no room for the page")?;
    content.setWantsLayer(true);
    let layer = content.layer().context("no room for the page")?;
    layer.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
    layer.setCornerRadius(ROUND);
    layer.setMasksToBounds(true);
    Ok(panel)
}

fn put_page_in(page: &NSView, panel: &NSPanel) -> Result<()> {
    let content = panel.contentView().context("no room for the page")?;
    video_area::make_see_through(page);
    page.setFrame(content.bounds());
    page.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    content.addSubview(page);
    // A page otherwise only hears about the mouse in the window that has the keyboard, which this one never has.
    let options = NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::InVisibleRect
        | NSTrackingAreaOptions::ActiveAlways;
    // SAFETY: the page knows what to do with the mouse, as every view does. The area goes away together with it.
    let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), page.bounds(), options, Some(page), None) };
    page.addTrackingArea(&area);
    Ok(())
}

/// Puts the videos back in the app and removes the window. Never call this from the main thread.
pub fn close(app: &AppHandle) -> Result<()> {
    // Always, as a window that disappears would take the videos with it.
    video_area::move_to(app, false)?;
    remove_panel(app)?;
    if let Some(window) = app.get_webview_window(LABEL) {
        window.destroy()?;
    }
    *STATE.lock().unwrap_or_else(PoisonError::into_inner) = Value::Null;
    Ok(())
}

fn remove_panel(app: &AppHandle) -> Result<()> {
    on_main_thread(app, |_| {
        let Some(MainOnly(old)) = panel().take() else { return };
        if let Err(e) = save(old.frame()) {
            log(format!("{:?}", e.context("Couldn't remember where Picture in Picture is")));
        }
        stop_dragging();
        old.close();
    })
}

thread_local! {
    /// What follows the mouse while it's being moved.
    static MOUSE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// Moves it along with the mouse, until the button is let go. Only call this on the main thread, while that is down.
pub fn drag() {
    let Some(panel) = MainThreadMarker::new().and_then(|_| panel().as_ref().map(|x| x.0.clone())) else { return };
    let last = Cell::new(None);
    let follow = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: the Mac gives an event, which it gets back unchanged.
        let news = unsafe { event.as_ref() };
        // Counted from the top left of the screen, whatever the window does.
        let place = news.CGEvent().map(|x| CGEvent::location(Some(&x)));
        // Anything else means that the button isn't down anymore.
        let Some(now) = place.filter(|_| news.r#type() == NSEventType::LeftMouseDragged) else {
            stop_dragging();
            return event.as_ptr();
        };
        if let Some(CGPoint { x, y }) = last.replace(Some(now)) {
            let NSPoint { x: left, y: bottom } = panel.frame().origin;
            panel.setFrameOrigin(NSPoint::new(left + now.x - x, bottom - now.y + y));
        }
        event.as_ptr()
    });
    stop_dragging();
    let mask = NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp | NSEventMask::LeftMouseDown | NSEventMask::MouseMoved;
    // SAFETY: it gives back the event, as it should.
    let watcher = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &follow) };
    MOUSE.set(watcher);
}

fn stop_dragging() {
    if let Some(watcher) = MOUSE.take() {
        // SAFETY: what adding it gave.
        unsafe { NSEvent::removeMonitor(&watcher) };
    }
}

/// Resizes it by a corner, given whether that is on the right and at the bottom. The opposite one stays where it is. `width` is in
/// pixels. Only call this on the main thread.
pub fn resize(_: &WebviewWindow, width: f64, right: bool, bottom: bool) -> Result<()> {
    MainThreadMarker::new().context("not the main thread")?;
    let panel = panel();
    let MainOnly(panel) = panel.as_ref().context("It's closed")?;
    let screen = Screen::of(&*panel.screen().context("no screen")?);
    let NSRect { origin, size } = panel.frame();
    let width = screen.limit(width / panel.backingScaleFactor());
    let place = Place {
        x: if right { origin.x } else { origin.x + size.width - width },
        y: if bottom { origin.y + size.height - get_height(width) } else { origin.y },
        width,
    };
    panel.setFrame_display(place.to_frame(), true);
    if let Some(page) = panel.contentView().and_then(|x| x.subviews().lastObject()) {
        video_area::arrange_in_pip(&page);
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
    app.emit_to(MAIN, ACTION_EVENT, action)?;
    Ok(())
}

/// The Mac doesn't count minimising as a new size, see `watch`.
pub fn main_resized(_: &tauri::Window) {}

/// Tells the app's page when its window is minimised, or comes back. Call once there is a window.
pub fn watch(app: &AppHandle) -> Result<()> {
    let own = app.clone();
    app.get_webview_window(MAIN).context("no main window")?.with_webview(move |page| {
        // SAFETY: as in `show`.
        let Some(window) = (unsafe { page.inner().cast::<NSView>().as_ref() }).and_then(|x| x.window()) else { return };
        // SAFETY: names that the Mac itself has.
        let (goes, returns, other_screen) = unsafe {
            (
                NSWindowWillMiniaturizeNotification,
                NSWindowDidDeminiaturizeNotification,
                NSWindowDidChangeBackingPropertiesNotification,
            )
        };
        let tell = |app: AppHandle, minimized: bool| move || _ = app.emit_to(MAIN, MINIMIZED_EVENT, minimized);
        on_news(goes, Some(&window), tell(own.clone(), true));
        on_news(returns, Some(&window), tell(own.clone(), false));
        // Of every window: the small one can also go to a screen with larger pixels.
        on_news(other_screen, None, move || video_area::screen_changed(&own));
    })?;
    Ok(())
}

/// For as long as the app runs.
fn on_news(name: &NSNotificationName, window: Option<&NSWindow>, work: impl Fn() + 'static) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| work());
    // SAFETY: the Mac calls it on the thread that the news is from, which is the main one for windows. It keeps the block itself.
    let watcher = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            window.map(|x| x as &AnyObject),
            None,
            &block,
        )
    };
    std::mem::forget(watcher);
}

fn save(NSRect { origin, size }: NSRect) -> Result<()> {
    let place = Place { x: origin.x, y: origin.y, width: size.width };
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

    const LEFT: Screen = Screen { x: 0.0, y: 70.0, width: 1440.0, height: 797.0 };
    const RIGHT: Screen = Screen { x: 1440.0, y: -5.0, width: 1920.0, height: 1055.0 };

    #[test]
    fn starts_in_the_corner_of_the_apps_screen() {
        let place = choose_place(None, &[LEFT, RIGHT], Some(RIGHT));
        assert_eq!(place, Some(Place { x: 2940.0, y: 15.0, width: 400.0 }));
        assert_eq!(choose_place(None, &[LEFT], None), Some(Place { x: 1020.0, y: 90.0, width: 400.0 }));
        assert_eq!(choose_place(None, &[], None), None);
    }

    #[test]
    fn goes_back_to_where_it_was() {
        let last = Place { x: 2000.0, y: 100.0, width: 640.0 };
        assert_eq!(choose_place(Some(last), &[LEFT, RIGHT], Some(LEFT)), Some(last));
        // That screen is no longer there.
        assert_eq!(choose_place(Some(last), &[LEFT], Some(LEFT)), Some(LEFT.get_normal()));
        // Partly off the screen.
        let place = choose_place(Some(Place { x: -50.0, y: 10.0, width: 400.0 }), &[LEFT], None);
        assert_eq!(place, Some(Place { x: 0.0, y: 70.0, width: 400.0 }));
    }

    #[test]
    fn has_a_sensible_size() {
        assert_eq!(LEFT.limit(10.0), 240.0);
        assert_eq!(LEFT.limit(5000.0), 1134.0);
    }
}
