//! The menu at the top of the Mac's screen.

use tauri::{
    App,
    menu::{Menu, MenuItem, MenuItemKind},
};

const QUIT: &str = "mac-quit";

/// The ordinary menu, but with a Quit that lets a recording be finished first. The Mac's own one closes the app at once.
pub fn build(app: &App) -> tauri::Result<()> {
    let menu = Menu::default(app.handle())?;
    if let Some(MenuItemKind::Submenu(first)) = menu.items()?.first() {
        let count = first.items()?.len();
        first.remove_at(count - 1)?;
        first.append(&MenuItem::with_id(app, QUIT, "Quit Mango IPTV Player", true, Some("Cmd+Q"))?)?;
    }
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        if event.id.as_ref() == QUIT {
            crate::ask_to_quit(app);
        }
    });
    Ok(())
}
