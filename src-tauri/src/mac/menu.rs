//! The menu at the top of the Mac's screen.

use std::{ffi::c_char, sync::OnceLock};

use objc2::{
    MainThreadMarker,
    ffi::class_addMethod,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_app_kit::NSApplication;
use tauri::{
    App, AppHandle, Emitter, Runtime,
    menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu, SubmenuBuilder},
};

/// In front of the page's own names (`TrayChoice` in tray.service.ts), as the icon next to the clock has some of these too.
const OWN: &str = "mac-";
const QUIT: &str = "quit";

static APP: OnceLock<AppHandle> = OnceLock::new();

fn item<R: Runtime>(app: &App<R>, id: &str, name: &str, keys: &str) -> tauri::Result<MenuItem<R>> {
    MenuItem::with_id(app, format!("{OWN}{id}"), name, true, (!keys.is_empty()).then_some(keys))
}

fn go<R: Runtime>(app: &App<R>) -> tauri::Result<Submenu<R>> {
    SubmenuBuilder::new(app, "Go")
        .item(&item(app, "home", "Home", "Cmd+1")?)
        .item(&item(app, "live", "Live TV", "Cmd+2")?)
        .item(&item(app, "movies", "Movies", "Cmd+3")?)
        .item(&item(app, "series", "Series", "Cmd+4")?)
        .item(&item(app, "favourites", "Favourites", "Cmd+5")?)
        .separator()
        .item(&item(app, "recordings", "Recordings", "Cmd+6")?)
        .item(&item(app, "downloads", "Downloads", "Cmd+7")?)
        .separator()
        .item(&item(app, "last", "Last Channel", "Cmd+L")?)
        .build()
}

pub fn build(app: &App) -> tauri::Result<()> {
    let name = "Mango IPTV Player";
    let about = AboutMetadata {
        name: Some(name.into()),
        version: Some(app.package_info().version.to_string()),
        credits: Some("Based on Fred TV (Open TV) by Fredolx. Free software under the GPL-2.0.".into()),
        icon: app.default_window_icon().cloned(),
        ..Default::default()
    };
    let own = SubmenuBuilder::new(app, name)
        .item(&PredefinedMenuItem::about(app, Some(&format!("About {name}")), Some(about))?)
        .item(&item(app, "update", "Check for Updates…", "")?)
        .separator()
        .item(&item(app, "settings", "Settings…", "Cmd+,")?)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        // The Mac's own one closes the app at once, also in the middle of a recording.
        .item(&item(app, QUIT, &format!("Quit {name}"), "Cmd+Q")?)
        .build()?;
    let file = SubmenuBuilder::new(app, "File")
        .item(&item(app, "refresh", "Refresh Playlist…", "Cmd+R")?)
        .separator()
        .close_window()
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .item(&item(app, "search", "Search", "Cmd+F")?)
        .build()?;
    let view = SubmenuBuilder::new(app, "View").fullscreen().build()?;
    let window = SubmenuBuilder::new(app, "Window").minimize().maximize().build()?;
    let help = SubmenuBuilder::new(app, "Help").item(&item(app, "shortcuts", "Keyboard Shortcuts", "Cmd+/")?).build()?;
    app.set_menu(Menu::with_items(app, &[&own, &file, &edit, &view, &go(app)?, &window, &help])?)?;
    app.on_menu_event(|app, event| match event.id.as_ref().strip_prefix(OWN) {
        Some(QUIT) => crate::ask_to_quit(app),
        Some(choice) => {
            crate::open_window(app);
            _ = app.emit("tray", choice);
        }
        None => {}
    });
    catch_quit(app.handle());
    Ok(())
}

/// Quit in the Dock's menu, and logging out, go around the menu above.
fn catch_quit(app: &AppHandle) {
    let Some(delegate) = MainThreadMarker::new().and_then(|x| NSApplication::sharedApplication(x).delegate()) else {
        return;
    };
    _ = APP.set(app.clone());
    let delegate: &AnyObject = delegate.as_ref();
    let class: *const AnyClass = delegate.class();
    // It gets the delegate, the name and the application, and answers with a number.
    let kinds: *const c_char = c"Q@:@".as_ptr();
    // SAFETY: the function is made for these kinds, and never goes away. Tauri has none with this name.
    unsafe {
        let function = std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> usize, Imp>(may_quit);
        class_addMethod(class.cast_mut(), sel!(applicationShouldTerminate:), function, kinds);
    }
}

extern "C-unwind" fn may_quit(_: &AnyObject, _: Sel, _: &AnyObject) -> usize {
    const NOT_YET: usize = 0;
    const NOW: usize = 1;
    // The last one also when a recording is over, but not an mp4 yet.
    let busy =
        || crate::embedded::is_playing() || crate::scheduled::get_warning().is_some() || crate::scheduled::is_recording();
    match APP.get() {
        // It closes by itself once everything is saved.
        Some(app) if busy() => {
            crate::ask_to_quit(app);
            NOT_YET
        }
        Some(app) => {
            crate::window_place::save(app);
            NOW
        }
        None => NOW,
    }
}
