#[cfg(any(target_os = "macos", target_os = "windows"))]
use anyhow::Context;
use anyhow::Error;

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tokio::sync::Mutex;
use types::{
    AppState, Channel, CustomChannel, CustomChannelExtraData, EPGNotify, Filters, Group,
    IdName, NetworkInfo, Settings, Source,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use {
    std::sync::LazyLock,
    tauri::{
        menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    },
};

pub mod age;
pub mod app_dirs;
pub mod backup;
pub mod bulk_action_type;
pub mod cache;
pub mod cast;
pub mod details;
#[cfg(all(debug_assertions, windows))]
mod dev_desktop;
pub mod downloads;
pub mod edits;
pub mod embedded;
pub mod epg;
#[cfg_attr(target_os = "macos", path = "mac/explorer.rs")]
pub mod explorer;
pub mod extra_guide;
pub mod guide;
pub mod home;
pub mod versions;
pub mod catch_up;
pub mod library;
pub mod log;
pub mod logos;
#[cfg(target_os = "macos")]
#[path = "mac/awake.rs"]
mod mac_awake;
#[cfg(target_os = "macos")]
#[path = "mac/menu.rs"]
mod mac_menu;
#[cfg(target_os = "macos")]
#[path = "mac/mpv.rs"]
mod mac_mpv;
#[cfg(target_os = "macos")]
#[path = "mac/quicktime.rs"]
mod mac_quicktime;
#[cfg(target_os = "macos")]
#[path = "mac/system.rs"]
mod mac_system;
#[cfg(target_os = "macos")]
#[path = "mac/youtube_page.rs"]
mod mac_youtube_page;
#[cfg(target_os = "macos")]
#[path = "mac/video.rs"]
mod mac_video;
pub mod m3u;
pub mod media_type;
pub mod mpv;
pub mod pictures;
#[cfg_attr(target_os = "macos", path = "mac/pip.rs")]
pub mod pip;
pub mod popular;
pub mod progress;
pub mod refresh;
pub mod restream;
pub mod saved;
pub mod scheduled;
pub mod settings;
pub mod setup;
pub mod share;
pub mod skips;
pub mod speaker;
pub mod sports;
pub mod sort_type;
pub mod source_type;
pub mod sql;
pub mod titles;
pub mod tmdb;
pub mod trim;
pub mod types;
pub mod update;
pub mod utils;
#[cfg_attr(target_os = "macos", path = "mac/video_area.rs")]
pub mod video_area;
pub mod view_type;
pub mod voice;
pub mod vpn;
pub mod window_place;
pub mod xtream;
pub mod youtube;

#[cfg(any(target_os = "macos", target_os = "windows"))]
static ENABLE_TRAY_ICON: LazyLock<bool> = LazyLock::new(|| {
    settings::get_settings()
        .and_then(|s| s.enable_tray_icon.context("no value"))
        .unwrap_or(true)
});

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    vpn::start_for_page();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let window = app.get_webview_window("main").expect("no main window");
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_libmpv::init())
        .invoke_handler(tauri::generate_handler![
            add_playlist,
            cancel_setup,
            play,
            play_embedded,
            set_embedded,
            get_embedded_details,
            skip_embedded,
            seek_embedded,
            find_cut,
            trim_recording,
            rename_recording,
            find_youtube,
            place_embedded,
            open_pip,
            close_pip,
            update_pip,
            get_pip,
            use_pip,
            drag_pip,
            resize_pip,
            next_embedded,
            stop_embedded,
            record_embedded,
            find_speakers,
            add_speaker,
            cast_sound,
            stop_casting,
            change_speaker,
            open_firewall,
            set_fullscreen,
            get_settings,
            update_settings,
            open_saved_folder,
            show_file,
            get_download_folder,
            get_file_size,
            get_saved_files,
            add_downloads,
            cancel_downloads,
            retry_downloads,
            delete_saved_file,
            search,
            bulk_update,
            refresh_playlists,
            cancel_refresh,
            reorder_favorites,
            get_episodes,
            favorite_channel,
            unfavorite_channel,
            source_name_exists,
            get_sources,
            delete_source,
            get_enabled_sources,
            toggle_source,
            delete_database,
            create_backup,
            restore_backup,
            set_always_on_top,
            add_custom_channel,
            get_custom_channel_extra_data,
            edit_custom_channel,
            delete_custom_channel,
            add_custom_source,
            share_custom_channel,
            group_auto_complete,
            edit_custom_channel,
            edit_custom_group,
            add_custom_group,
            delete_custom_group,
            group_not_empty,
            group_exists,
            share_custom_group,
            share_custom_source,
            import,
            channel_exists,
            update_source,
            get_catch_up_channels,
            get_past_programmes,
            get_catch_up_address,
            find_catch_up_way,
            get_channel_versions,
            add_epg,
            remove_epg,
            get_reminders,
            on_start_check_epg,
            start_restream,
            stop_restream,
            watch_self,
            get_network_info,
            share_restream,
            add_last_watched,
            backup_favs,
            restore_favs,
            clear_history,
            is_container,
            cancel_play,
            hide_channel,
            hide_group,
            remove_from_history,
            get_expiry,
            get_home_news,
            listen,
            stop_listening,
            organise_library,
            get_categories,
            get_totals,
            get_show_episodes,
            get_episodes_after,
            get_details,
            get_cast,
            get_with_actor,
            search_actors,
            find_saved_title,
            get_episode_of,
            get_progress,
            reset_progress,
            get_resettable,
            reset_part,
            get_age,
            get_stream_limit,
            is_show_started,
            get_unfinished,
            get_popular,
            get_artwork,
            get_recently_added,
            get_skips,
            get_poster,
            get_rating,
            get_edit,
            save_edit,
            get_edited,
            search_logos,
            search_titles,
            get_picture,
            refresh_guide,
            search_guide,
            get_sports,
            get_match_channels,
            get_match_details,
            get_sports_tables,
            get_sports_leaders,
            get_scheduled,
            add_scheduled,
            cancel_scheduled,
            find_update,
            get_now_playing,
            has_guide,
            get_guide_info,
            add_extra_guide,
            remove_extra_guide,
            search_guide_channels,
            use_chosen_guide,
            get_schedule,
            get_timeline,
            get_vpn,
            add_vpn,
            set_vpn_login,
            set_vpn,
            choose_vpn,
            rename_vpn,
            remove_vpn,
            check_vpn
        ])
        .register_asynchronous_uri_scheme_protocol("picture", |_, request, responder| {
            tauri::async_runtime::spawn(async move { responder.respond(pictures::answer(request).await) });
        })
        .setup(|app| {
            app.manage(Mutex::new(AppState {
                ..Default::default()
            }));
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if *ENABLE_TRAY_ICON {
                let _ = build_tray_icon(app);
            }
            // First, as the rest may use the internet.
            vpn::start(app.handle().clone());
            downloads::start(app.handle().clone());
            scheduled::start(app.handle().clone());
            open_page(app)?;
            mpv::warm_up();
            #[cfg(target_os = "macos")]
            {
                mac_menu::build(app)?;
                pip::watch(app.handle())?;
            }
            // Those from before, or that ended together with the app.
            #[cfg(target_os = "macos")]
            tauri::async_runtime::spawn_blocking(mac_quicktime::fix_recordings);
            #[cfg(windows)]
            set_window_icons(app)?;
            window_place::restore(app.handle())?;
            Ok(())
        })
        .on_window_event(|_window, event| {
            if _window.label() == pip::LABEL {
                match event {
                    tauri::WindowEvent::Resized(_) => video_area::window_resized(_window),
                    // Alt and F4, for example.
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        _ = pip::act(_window.app_handle(), "close");
                    }
                    _ => {}
                }
                return;
            }
            window_place::window_event(_window.app_handle(), event);
            explorer::window_event(_window, event);
            match event {
                tauri::WindowEvent::Resized(_) => {
                    video_area::window_resized(_window);
                    pip::main_resized(_window);
                }
                tauri::WindowEvent::CloseRequested { api, .. } if !*ENABLE_TRAY_ICON && scheduled::get_warning().is_some() => {
                    api.prevent_close();
                    ask_to_quit(_window.app_handle());
                }
                tauri::WindowEvent::CloseRequested { api, .. } if embedded::is_playing() => {
                    // Lets a recording be finished first, then closes again.
                    api.prevent_close();
                    _ = _window.hide();
                    let window = _window.clone();
                    tauri::async_runtime::spawn(async move {
                        close_pip_window(window.app_handle().clone()).await;
                        embedded::stop_all().await;
                        if !*ENABLE_TRAY_ICON {
                            _ = window.destroy();
                        }
                    });
                }
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    if !*ENABLE_TRAY_ICON {
                        return;
                    }

                    _window.hide().unwrap();
                    api.prevent_close();
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| match event {
            tauri::RunEvent::Exit => {
                let state = app.state::<Mutex<AppState>>();
                restream::kill_ffmpeg(&mut *state.blocking_lock());
                vpn::stop();
            }
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => open_window(app),
            _ => {}
        });
}

/// Asks first when there is something to record.
fn ask_to_quit(app: &AppHandle) {
    let Some(warning) = scheduled::get_warning() else {
        return quit(app);
    };
    let handle = app.clone();
    app.dialog()
        .message(warning)
        .title("Close Mango IPTV Player?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Close it".into(), "Keep it running".into()))
        .show(move |sure| {
            if sure {
                quit(&handle);
            }
        });
}

/// Lets everything be saved first.
fn quit(app: &AppHandle) {
    window_place::save(app);
    if let Some(window) = app.get_webview_window("main") {
        _ = window.hide();
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::join!(embedded::stop_all(), scheduled::stop_all());
        app.exit(0);
    });
}

/// Makes YouTube's player start at 1080p, by saving that as if it was picked with its cog. It would otherwise go by the size
/// of the video. What the user picks there later is kept. YouTube has no official way to ask for this.
const YOUTUBE_QUALITY: &str = r#"
if (location.hostname === "www.youtube.com") {
  try {
    const key = "yt-player-quality";
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    const now = Date.now();
    if (!saved || !(saved.expiration > now)) {
      const data = JSON.stringify({ quality: 1080, previousQuality: 720 });
      localStorage.setItem(key, JSON.stringify({ data, expiration: now + 360 * 24 * 3600 * 1000, creation: now }));
    }
  } catch {
    // Then it picks one itself.
  }
}
"#;

/// Makes the window. Links that want one of their own, such as those in YouTube's player, go to the user's browser.
fn open_page(app: &tauri::App) -> tauri::Result<()> {
    let config = &app.config().app.windows[0];
    let builder = tauri::WebviewWindowBuilder::from_config(app, config)?;
    #[cfg(target_os = "macos")]
    let builder = builder
        .proxy_url(vpn::get_page_proxy()?)
        .initialization_script_for_all_frames(mac_youtube_page::FULL_SCREEN);
    builder
        .initialization_script_for_all_frames(YOUTUBE_QUALITY)
        .on_new_window(|url, _| {
            if ["http", "https"].contains(&url.scheme()) {
                _ = open::that_detached(url.as_str());
            }
            tauri::webview::NewWindowResponse::Deny
        })
        // After F5 the page knows nothing of what was playing, which would carry on unseen.
        .on_page_load(|_, load| {
            if load.event() == tauri::webview::PageLoadEvent::Started {
                tauri::async_runtime::spawn(embedded::stop_all());
            }
        })
        .build()?;
    Ok(())
}

/// The menu of the icon next to the clock. Without an id it's a line.
#[cfg(any(target_os = "macos", target_os = "windows"))]
const TRAY_MENU: &[(&str, &str)] = &[
    ("open", "Open"),
    ("", ""),
    ("home", "Home"),
    ("live", "Live TV"),
    ("movies", "Movies"),
    ("series", "Series"),
    ("favourites", "Favourites"),
    ("search", "Search"),
    ("", ""),
    ("last", "Last Channel"),
    ("recordings", "Recordings"),
    ("downloads", "Downloads"),
    ("", ""),
    ("refresh", "Refresh Playlist"),
    ("settings", "Settings"),
    ("", ""),
    ("shortcuts", "Shortcuts"),
    ("update", "Check for Updates"),
    ("", ""),
    ("quit", "Quit"),
];

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn open_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn build_tray_icon(app: &mut tauri::App) -> anyhow::Result<()> {
    let menu = Menu::new(app)?;
    for (id, name) in TRAY_MENU {
        let item: Box<dyn IsMenuItem<_>> = if id.is_empty() {
            Box::new(PredefinedMenuItem::separator(app)?)
        } else {
            Box::new(MenuItem::with_id(app, *id, *name, true, None::<&str>)?)
        };
        menu.append(item.as_ref())?;
    }
    TrayIconBuilder::new()
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "quit" => {
                ask_to_quit(app);
            }
            "open" => open_window(app),
            // The menu at the top of a Mac's screen comes by here too.
            choice if TRAY_MENU.iter().any(|x| x.0 == choice) => {
                open_window(app);
                // The page does the rest, in tray.service.ts.
                _ = app.emit("tray", choice);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => open_window(tray.app_handle()),
            _ => {}
        })
        .icon(get_small_icon(app))
        .build(app)?;
    Ok(())
}

/// The simple mango next to the name of the window, and the logo in the taskbar and when switching windows.
#[cfg(windows)]
fn set_window_icons(app: &tauri::App) -> anyhow::Result<()> {
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            GetSystemMetrics, ICON_BIG, IDI_APPLICATION, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CYICON,
            SendMessageW, WM_SETICON,
        },
    };
    let window = app.get_webview_window("main").context("no main window")?;
    window.set_icon(get_small_icon(app))?;
    // Windows would otherwise enlarge the small one. The logo is in the program itself, under this number.
    // SAFETY: the window exists, and a shared icon stays for as long as the program runs.
    unsafe {
        let (width, height) = (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON));
        let logo = LoadImageW(GetModuleHandleW(std::ptr::null()), IDI_APPLICATION, IMAGE_ICON, width, height, LR_SHARED);
        if !logo.is_null() {
            SendMessageW(window.hwnd()?.0 as _, WM_SETICON, ICON_BIG as usize, logo as isize);
        }
    }
    Ok(())
}

/// A simple mango, as the logo has too much detail for this size.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn get_small_icon(app: &tauri::App) -> tauri::image::Image<'static> {
    let screen = app.primary_monitor().ok().flatten();
    if screen.is_some_and(|x| x.scale_factor() <= 1.0) {
        // Drawn at this size, so Windows doesn't blur it.
        tauri::include_image!("icons/tray-16.png")
    } else {
        tauri::include_image!("icons/tray-32.png")
    }
}

fn map_err_frontend(e: Error) -> String {
    return format!("{:?}", e);
}

#[tauri::command]
async fn add_playlist(app: AppHandle, source: Source) -> Result<setup::Added, setup::Failure> {
    setup::add_playlist(app, source).await
}

#[tauri::command]
fn cancel_setup() {
    setup::cancel();
}

#[tauri::command]
async fn play(
    channel: Channel,
    record: bool,
    record_path: Option<String>,
    safe_mode: bool,
    state: State<'_, Mutex<AppState>>,
) -> Result<(), String> {
    mpv::play(channel, record, record_path, safe_mode, state)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn play_embedded(
    app: AppHandle,
    channel: Channel,
    request: embedded::PlayRequest,
    state: State<'_, Mutex<AppState>>,
) -> Result<(), String> {
    embedded::play(app, channel, request, state)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn set_embedded(
    app: AppHandle,
    session: u32,
    setting: embedded::PlayerSetting,
) -> Result<(), String> {
    embedded::set(app, session, setting)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn get_embedded_details(
    app: AppHandle,
    session: u32,
) -> Result<embedded::StreamDetails, String> {
    embedded::get_details(app, session)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn place_embedded(
    app: AppHandle,
    areas: Vec<(u32, video_area::Area)>,
) -> Result<(), String> {
    embedded::place(app, areas).await.map_err(map_err_frontend)
}

/// Moves what plays to a small window that stays in front, and puts it in these places there.
#[tauri::command]
async fn open_pip(app: AppHandle, areas: Vec<(u32, video_area::Area)>) -> Result<(), String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || pip::open(&handle))
        .await
        .map_err(|e| map_err_frontend(e.into()))?
        .map_err(map_err_frontend)?;
    embedded::place(app, areas).await.map_err(map_err_frontend)
}

/// Moves it back to the app.
#[tauri::command]
async fn close_pip(app: AppHandle, areas: Vec<(u32, video_area::Area)>) -> Result<(), String> {
    close_pip_window(app.clone()).await;
    embedded::place(app, areas).await.map_err(map_err_frontend)
}

async fn close_pip_window(app: AppHandle) {
    if let Ok(Err(e)) = tauri::async_runtime::spawn_blocking(move || pip::close(&app)).await {
        log::log(format!("{:?}", e.context("Couldn't close Picture in Picture")));
    }
}

/// What the buttons of the small window should show.
#[tauri::command]
fn update_pip(app: AppHandle, state: serde_json::Value) -> Result<(), String> {
    pip::set_state(&app, state).map_err(map_err_frontend)
}

#[tauri::command]
fn get_pip() -> serde_json::Value {
    pip::get_state()
}

/// One of its buttons was used.
#[tauri::command]
fn use_pip(app: AppHandle, action: String) -> Result<(), String> {
    pip::act(&app, &action).map_err(map_err_frontend)?;
    if action == "back" {
        open_window(&app);
    }
    Ok(())
}

#[tauri::command]
fn drag_pip(window: tauri::WebviewWindow) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        _ = window;
        pip::drag();
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    window.start_dragging().map_err(|e| e.to_string())
}

#[tauri::command]
fn resize_pip(window: tauri::WebviewWindow, width: f64, right: bool, bottom: bool) -> Result<(), String> {
    pip::resize(&window, width, right, bottom).map_err(map_err_frontend)
}

#[tauri::command]
async fn skip_embedded(
    app: AppHandle,
    session: u32,
    seconds: f64,
    live: bool,
) -> Result<(), String> {
    embedded::skip(app, session, seconds, live)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn seek_embedded(app: AppHandle, session: u32, seconds: f64) -> Result<(), String> {
    embedded::seek_to(app, session, seconds)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn next_embedded(app: AppHandle, session: u32) -> Result<(), String> {
    embedded::next_episode(app, session)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn stop_embedded(session: u32) {
    embedded::stop(session);
}

#[tauri::command]
async fn record_embedded(
    app: AppHandle,
    session: u32,
    on: bool,
    path: Option<String>,
) -> Result<Option<String>, String> {
    embedded::record(app, session, on, path)
        .await
        .map_err(map_err_frontend)
}

/// Chromecasts on the network. Takes a few seconds.
#[tauri::command]
async fn find_speakers() -> Result<Vec<speaker::Speaker>, String> {
    speaker::find().await.map_err(map_err_frontend)
}

/// One that wasn't found, by its address.
#[tauri::command]
fn add_speaker(address: String) -> Result<speaker::Speaker, String> {
    speaker::from_address(&address).map_err(|e| e.to_string())
}

/// Plays the sound of a video on a speaker. Resolves when it's back on this PC.
#[tauri::command]
async fn cast_sound(app: AppHandle, session: u32, speaker: speaker::Speaker, title: String, shift: f64) -> Result<(), String> {
    let result = speaker::cast(app, session, speaker, title, shift).await;
    result.map_err(|e| {
        log::log(format!("The speaker stopped: {e:?}"));
        e.to_string()
    })
}

#[tauri::command]
fn stop_casting() {
    speaker::stop();
}

#[tauri::command]
fn change_speaker(session: u32, change: speaker::Command) {
    speaker::tell(session, change);
}

/// Where Windows keeps which apps may be reached from the network.
#[tauri::command]
fn open_firewall() -> Result<(), String> {
    std::process::Command::new("control.exe")
        .args(["/name", "Microsoft.WindowsFirewall", "/page", "pageConfigureApps"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_fullscreen(app: AppHandle, fullscreen: bool) -> Result<(), String> {
    embedded::set_fullscreen(&app, fullscreen).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_settings() -> Result<Settings, String> {
    settings::get_settings().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn update_settings(settings: Settings) -> Result<(), String> {
    settings::update_settings(settings).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn show_file(app: AppHandle, path: String) -> Result<(), String> {
    settings::show_file(&app, &path).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn open_saved_folder(app: AppHandle, downloads: bool) -> Result<(), String> {
    settings::open_saved_folder(&app, downloads).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_file_size(app: AppHandle, channel: Channel) -> Result<downloads::FileSize, String> {
    downloads::get_file_size(&app, channel).await.map_err(map_err_frontend)
}

/// The folder, and how many bytes still fit there.
#[tauri::command(async)]
fn get_download_folder() -> Result<(String, Option<u64>), String> {
    let folder = settings::get_download_folder().map_err(map_err_frontend)?;
    let free = settings::get_free_space(&folder);
    Ok((folder, free))
}

#[tauri::command(async)]
fn get_saved_files() -> Result<Vec<saved::SavedFile>, String> {
    saved::list().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn add_downloads(app: AppHandle, items: Vec<saved::NewDownload>) -> Result<saved::Added, String> {
    let added = saved::add_downloads(items).map_err(map_err_frontend);
    // Also when one of them failed, as the ones before it are on the list.
    downloads::wake(&app);
    added
}

#[tauri::command(async)]
fn cancel_downloads(app: AppHandle, ids: Vec<i64>) -> Result<(), String> {
    downloads::cancel(&app, ids).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn retry_downloads(app: AppHandle, ids: Vec<i64>) -> Result<(), String> {
    for id in ids {
        saved::set_problem(id, None).map_err(map_err_frontend)?;
    }
    downloads::wake(&app);
    Ok(())
}

#[tauri::command]
async fn find_cut(app: AppHandle, session: u32, seconds: f64) -> Result<f64, String> {
    embedded::find_cut(app, session, seconds).await.map_err(map_err_frontend)
}

/// Returns the path of the file it's in.
#[tauri::command]
async fn trim_recording(id: i64, start: f64, end: f64, replace: bool, title: String) -> Result<String, String> {
    let path = trim::trim(id, start, end, replace, &title).await.map_err(map_err_frontend)?;
    Ok(path.to_string_lossy().into_owned())
}

/// Returns the path it has now.
#[tauri::command(async)]
fn rename_recording(id: i64, title: String) -> Result<String, String> {
    let path = saved::rename_recording(id, &title).map_err(map_err_frontend)?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn find_youtube(link: String) -> Result<youtube::Video, String> {
    youtube::find(&link).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn delete_saved_file(app: AppHandle, id: i64) -> Result<(), String> {
    saved::delete(id).map_err(map_err_frontend)?;
    downloads::wake(&app);
    Ok(())
}

#[tauri::command(async)]
fn search(filters: Filters) -> Result<Vec<Channel>, String> {
    sql::search(filters).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn bulk_update(filters: Filters, action: u8) -> Result<(), String> {
    sql::bulk_update(filters, action).map_err(map_err_frontend)
}

#[tauri::command]
async fn refresh_playlists(
    app: AppHandle,
    id: u64,
    only: Option<i64>,
) -> Result<Option<Vec<refresh::Outcome>>, String> {
    refresh::refresh(app, id, only).await.map_err(map_err_frontend)
}

#[tauri::command]
fn cancel_refresh(id: u64) {
    refresh::cancel(id);
}

#[tauri::command(async)]
fn reorder_favorites(ids: Vec<i64>, filters: Filters) -> Result<(), String> {
    sql::reorder_favorites(ids, filters).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_episodes(channel: Channel) -> Result<(), String> {
    xtream::get_episodes(channel)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command(async)]
fn favorite_channel(channel_id: i64) -> Result<(), String> {
    sql::favorite_channel(channel_id, true).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn unfavorite_channel(channel_id: i64) -> Result<(), String> {
    sql::favorite_channel(channel_id, false).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn hide_channel(id: i64, hidden: bool) -> Result<(), String> {
    sql::hide_channel(id, hidden).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn hide_group(id: i64, hidden: bool, media_type: u8) -> Result<(), String> {
    sql::hide_group(id, hidden, media_type).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn remove_from_history(id: i64) -> Result<(), String> {
    let forget = || sql::get_channels_by_ids(&[id])?.iter().try_for_each(progress::forget);
    forget().map_err(map_err_frontend)?;
    sql::remove_last_watched(id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn source_name_exists(name: String) -> Result<bool, String> {
    sql::source_name_exists(&name).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_sources() -> Result<Vec<Source>, String> {
    sql::get_sources().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_enabled_sources() -> Result<Vec<Source>, String> {
    sql::get_enabled_sources().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn delete_source(id: i64) -> Result<(), String> {
    let added = extra_guide::get_added(id).unwrap_or_default();
    sql::delete_source(id).map_err(map_err_frontend)?;
    // A new playlist can get the same number.
    for key in std::iter::once(id).chain(added.into_iter().map(|x| x.key)) {
        if let Err(e) = guide::forget(key).and_then(|_| edits::forget_guide(key)) {
            log::log(format!("Failed to remove the guide of a playlist: {e:?}"));
        }
    }
    Ok(())
}

#[tauri::command(async)]
fn toggle_source(value: bool, source_id: i64) -> Result<(), String> {
    sql::set_source_enabled(value, source_id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn delete_database(app: AppHandle) -> Result<(), String> {
    utils::create_nuke_request().map_err(map_err_frontend)?;
    app.exit(0);
    Ok(())
}

#[tauri::command(async)]
fn create_backup(path: String) -> Result<(), String> {
    backup::create(&path).map_err(map_err_frontend)
}

/// The app starts again to put it back.
#[tauri::command]
async fn restore_backup(app: AppHandle, path: String) -> Result<(), String> {
    backup::request_restore(&path).map_err(map_err_frontend)?;
    tokio::join!(embedded::stop_all(), scheduled::stop_all());
    app.request_restart();
    Ok(())
}

#[tauri::command]
fn set_always_on_top(window: tauri::WebviewWindow, on: bool) -> Result<(), String> {
    explorer::forget_on_top();
    window.set_always_on_top(on).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn add_custom_channel(channel: CustomChannel) -> Result<(), String> {
    sql::do_tx(|tx| sql::add_custom_channel(tx, channel)).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn edit_custom_channel(channel: CustomChannel) -> Result<(), String> {
    sql::edit_custom_channel(channel).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn delete_custom_channel(id: i64) -> Result<(), String> {
    sql::delete_custom_channel(id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_custom_channel_extra_data(
    id: i64,
    group_id: Option<i64>,
) -> Result<CustomChannelExtraData, String> {
    sql::get_custom_channel_extra_data(id, group_id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn add_custom_source(name: String) -> Result<(), String> {
    sql::do_tx(|tx| sql::create_or_find_source_by_name(tx, &mut sql::get_custom_source(name)))
        .map_err(map_err_frontend)?;
    Ok(())
}

#[tauri::command(async)]
fn share_custom_channel(channel: Channel, path: String) -> Result<(), String> {
    share::share_custom_channel(channel, path).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn group_auto_complete(query: Option<String>, source_id: i64) -> Result<Vec<IdName>, String> {
    sql::group_auto_complete(query, source_id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn edit_custom_group(group: Group) -> Result<(), String> {
    sql::edit_custom_group(group).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn add_custom_group(group: Group) -> Result<(), String> {
    sql::do_tx(|tx| {
        sql::add_custom_group(tx, group)?;
        Ok(())
    })
    .map_err(map_err_frontend)
}

#[tauri::command(async)]
fn delete_custom_group(
    id: i64,
    new_id: Option<i64>,
    do_channels_update: bool,
) -> Result<(), String> {
    sql::delete_custom_group(id, new_id, do_channels_update).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn group_not_empty(id: i64) -> Result<bool, String> {
    sql::group_not_empty(id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn group_exists(name: String, source_id: i64) -> Result<bool, String> {
    sql::group_exists(&name, source_id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn share_custom_group(group: Channel, path: String) -> Result<(), String> {
    share::share_custom_group(group, path).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn share_custom_source(source: Source, path: String) -> Result<(), String> {
    share::share_custom_source(source, path).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn import(
    path: String,
    source_id: Option<i64>,
    name_override: Option<String>,
) -> Result<(), String> {
    share::import(path, source_id, name_override).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn channel_exists(name: String, url: String, source_id: i64) -> Result<bool, String> {
    sql::channel_exists(&name, &url, source_id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn update_source(mut source: Source) -> Result<(), String> {
    setup::fix_address(&mut source);
    sql::update_source(source).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn organise_library() -> Result<usize, String> {
    library::organise_existing().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_categories(
    source_ids: Vec<i64>,
    media_type: u8,
) -> Result<Vec<library::Category>, String> {
    library::get_categories(source_ids, media_type).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_totals(source_ids: Vec<i64>) -> Result<std::collections::HashMap<u8, i64>, String> {
    library::get_totals(source_ids).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_show_episodes(show: Channel) -> Result<Vec<library::Episode>, String> {
    library::get_show_episodes(show)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_episodes_after(channel: Channel) -> Result<Vec<Channel>, String> {
    sql::find_all_episodes_after(&channel).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_poster(channel: Channel) -> Result<Option<String>, String> {
    details::get_poster(channel).await.map_err(map_err_frontend)
}

/// What the user changed about it.
#[tauri::command]
fn get_edit(channel: Channel) -> edits::Edit {
    edits::get(&channel).unwrap_or_default()
}

/// Everything the user edited.
#[tauri::command(async)]
fn get_edited() -> Result<Vec<edits::Edited>, String> {
    edits::get_all().map_err(map_err_frontend)
}

/// Gives the channel as it's shown from now on.
#[tauri::command(async)]
fn save_edit(channel: Channel, edit: edits::Edit) -> Result<Channel, String> {
    edits::save(&channel, edit).map_err(map_err_frontend)?;
    let id = channel.id.unwrap_or_default();
    Ok(sql::get_channels_by_ids(&[id]).map_err(map_err_frontend)?.pop().unwrap_or(channel))
}

#[tauri::command]
async fn search_logos(query: String) -> Result<Vec<logos::Logo>, String> {
    logos::search(query).await.map_err(map_err_frontend)
}

/// Movies or shows, to choose the right one from.
#[tauri::command]
async fn search_titles(query: String, media_type: u8) -> Result<Vec<details::Title>, String> {
    details::search_titles(&query, media_type).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_rating(channel: Channel) -> Result<Option<details::Rating>, String> {
    details::get_rating(channel).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_picture(url: String) -> Result<tauri::ipc::Response, String> {
    details::get_picture(&url)
        .await
        .map(tauri::ipc::Response::new)
        .map_err(map_err_frontend)
}

/// How far these were watched, in the same order.
#[tauri::command(async)]
fn get_progress(channels: Vec<Channel>) -> Result<Vec<Option<progress::Progress>>, String> {
    progress::get(&channels).map_err(map_err_frontend)
}

/// So it starts from the beginning. Of a show, that is every episode.
#[tauri::command(async)]
fn reset_progress(channel: Channel) -> Result<Vec<i64>, String> {
    progress::reset(&channel).map_err(map_err_frontend)
}

/// What can be forgotten of a show. The season is the one that is open on its page.
#[tauri::command(async)]
fn get_resettable(channel: Channel, season: Option<i64>) -> Result<Option<progress::Resettable>, String> {
    progress::get_resettable(&channel, season).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn reset_part(channel: Channel, part: progress::Part) -> Result<Vec<i64>, String> {
    progress::reset_part(&channel, part).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn is_show_started(show: Channel) -> Result<bool, String> {
    progress::is_started(&show).map_err(map_err_frontend)
}

/// What to go on with, the last one first.
#[tauri::command(async)]
fn get_unfinished(source_ids: Vec<i64>, media_type: u8) -> Result<Vec<progress::Unfinished>, String> {
    progress::get_unfinished(&source_ids, media_type).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_popular(media_type: u8) -> Result<Vec<popular::Popular>, String> {
    popular::get(media_type).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_artwork(media_type: u8, number: i64) -> Result<tmdb::Artwork, String> {
    tmdb::get_artwork(media_type == media_type::SERIE, number).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_recently_added(media_type: u8) -> Result<Vec<Channel>, String> {
    popular::get_added(media_type).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_episode_of(channel: Channel) -> Result<Option<saved::EpisodeOf>, String> {
    saved::get_episode_of(&channel).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_cast(channel: Channel) -> Result<Vec<cast::Actor>, String> {
    cast::get(channel).await.map_err(map_err_frontend)
}

/// The other films and shows with this actor.
#[tauri::command]
async fn get_with_actor(channel: Option<Channel>, name: String, id: Option<i64>) -> Result<Vec<Channel>, String> {
    cast::get_others(channel, &name, id).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn search_actors(query: String) -> Result<Vec<cast::FoundActor>, String> {
    cast::search(&query).await.map_err(map_err_frontend)
}

/// The film or show of a download.
#[tauri::command(async)]
fn find_saved_title(id: i64) -> Result<Option<Channel>, String> {
    saved::find_title(id).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_skips(app: AppHandle, session: u32, channel: Channel, duration: f64) -> Result<skips::Skips, String> {
    skips::get(app, session, channel, duration).await.map_err(map_err_frontend)
}

/// The age rating of a film.
#[tauri::command]
async fn get_stream_limit(source_id: i64) -> Result<Option<u64>, String> {
    xtream::get_stream_limit(source_id).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_age(imdb_id: String) -> Result<Option<age::Age>, String> {
    age::get(&imdb_id).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_details(channel: Channel) -> Result<details::Details, String> {
    details::get_details(channel)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn refresh_guide(app: AppHandle, force: bool) -> Result<(), String> {
    guide::refresh(app, force).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn search_guide(query: String, source_ids: Vec<i64>) -> Result<Vec<guide::Showing>, String> {
    guide::search(&query, &source_ids).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_sports(again: bool, choices: String) -> Result<sports::Sports, String> {
    sports::get(again, &choices).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_match_channels(choices: String) -> Result<sports::Found, String> {
    sports::get_channels(&choices).map_err(map_err_frontend)
}

#[tauri::command]
async fn get_match_details(competition: String, id: String) -> Result<sports::Details, String> {
    sports::get_details(&competition, &id).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_sports_tables(competition: String) -> Result<Vec<sports::Table>, String> {
    sports::get_tables(&competition).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_sports_leaders(competition: String) -> Result<Vec<sports::Leader>, String> {
    sports::get_leaders(&competition).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_scheduled() -> Result<Vec<scheduled::Scheduled>, String> {
    scheduled::list().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn add_scheduled(app: AppHandle, channel: Channel, programme: guide::Programme) -> Result<(), String> {
    // Shown as it is.
    scheduled::add(&app, channel, programme).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn cancel_scheduled(app: AppHandle, id: i64) -> Result<(), String> {
    scheduled::cancel(&app, id).map_err(map_err_frontend)
}

#[tauri::command]
async fn find_update(app: AppHandle) -> Result<Option<String>, String> {
    update::find(&app).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_guide_info(source_id: i64) -> Result<extra_guide::Info, String> {
    extra_guide::get_info(source_id).map_err(map_err_frontend)
}

/// The errors are shown as they are.
#[tauri::command]
async fn add_extra_guide(app: AppHandle, source_id: i64, address: String) -> Result<(), String> {
    guide::add_extra(app, source_id, &address).await.map_err(|e| {
        log::log(format!("Failed to add a TV guide: {e:#}"));
        e.to_string()
    })
}

#[tauri::command]
async fn remove_extra_guide(app: AppHandle, key: i64) -> Result<(), String> {
    guide::remove_extra(app, key).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn search_guide_channels(query: String, source_id: Option<i64>) -> Result<Vec<guide::Listed>, String> {
    guide::search_lists(&query, source_id).map_err(map_err_frontend)
}

#[tauri::command]
async fn use_chosen_guide(app: AppHandle, channel: Channel) -> Result<bool, String> {
    guide::use_chosen(app, &channel).await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn has_guide() -> Result<bool, String> {
    guide::is_there().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_now_playing(channel_ids: Vec<i64>) -> Result<Vec<guide::NowPlaying>, String> {
    guide::get_now_playing(channel_ids).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_schedule(channel: Channel) -> Result<guide::Schedule, String> {
    guide::get_schedule(channel).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_timeline(channel_ids: Vec<i64>, from: i64, to: i64) -> Result<Vec<guide::Row>, String> {
    guide::get_timeline(channel_ids, from, to).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_catch_up_channels() -> Result<Vec<catch_up::CatchUp>, String> {
    catch_up::get_channels().map_err(map_err_frontend)
}

#[tauri::command]
async fn get_past_programmes(id: i64, shown_on: i64) -> Result<Vec<guide::Programme>, String> {
    catch_up::get_past(id, shown_on).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn get_catch_up_address(id: i64, start: i64, stop: i64, way: usize) -> Result<String, String> {
    catch_up::get_address(id, start, stop, way).await.map_err(map_err_frontend)
}

#[tauri::command]
async fn find_catch_up_way(id: i64, start: i64, stop: i64) -> Result<usize, String> {
    // In plain words already, without where it went wrong.
    catch_up::find_way(id, start, stop).await.map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_channel_versions(channel: Channel) -> Result<Vec<versions::Version>, String> {
    versions::get(&channel).map_err(map_err_frontend)
}

#[tauri::command]
async fn add_epg(
    state: State<'_, Mutex<AppState>>,
    app: AppHandle,
    epg: EPGNotify,
) -> Result<(), String> {
    epg::add_epg(state, app, epg)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command(async)]
async fn remove_epg(
    state: State<'_, Mutex<AppState>>,
    app: AppHandle,
    epg_id: String,
) -> Result<(), String> {
    epg::remove_epg(state, app, epg_id)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_reminders() -> Result<Vec<EPGNotify>, String> {
    sql::get_epgs().map_err(map_err_frontend)
}

#[tauri::command]
async fn on_start_check_epg(
    state: State<'_, Mutex<AppState>>,
    app: AppHandle,
) -> Result<(), String> {
    epg::on_start_check_epg(state, app)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn start_restream(
    port: u16,
    state: State<'_, Mutex<AppState>>,
    app: AppHandle,
    channel: Channel,
) -> Result<(), String> {
    crate::restream::start_restream(port, state, app, channel)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn stop_restream(state: State<'_, Mutex<AppState>>) -> Result<(), String> {
    crate::restream::stop_restream(state)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn watch_self(port: u16, state: State<'_, Mutex<AppState>>) -> Result<(), String> {
    restream::watch_self(port, state)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
async fn get_network_info() -> Result<NetworkInfo, String> {
    restream::get_network_info().await.map_err(map_err_frontend)
}

#[tauri::command(async)]
fn share_restream(address: String, channel: Channel, path: String) -> Result<(), String> {
    restream::share_restream(address, channel, path).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn add_last_watched(id: i64) -> Result<(), String> {
    sql::add_last_watched(id).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn backup_favs(id: i64, path: String) -> Result<(), String> {
    utils::backup_favs(id, path).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn restore_favs(id: i64, path: String) -> Result<(), String> {
    utils::restore_favs(id, path).map_err(map_err_frontend)
}

#[tauri::command(async)]
fn clear_history() -> Result<(), String> {
    progress::forget_all().map_err(map_err_frontend)?;
    sql::clear_history().map_err(map_err_frontend)
}

#[tauri::command(async)]
fn is_container() -> bool {
    utils::is_container()
}

#[tauri::command]
async fn cancel_play(
    source_id: i64,
    channel_id: i64,
    state: State<'_, Mutex<AppState>>,
) -> Result<(), String> {
    mpv::cancel_play(source_id, channel_id.to_string(), state)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command(async)]
fn get_home_news() -> Result<home::News, String> {
    home::get_news().map_err(map_err_frontend)
}

/// Hears one search through the microphone. What was understood so far goes to the page while somebody speaks.
#[tauri::command]
async fn listen(
    media_types: Vec<u8>,
    with_guide: bool,
    news: tauri::ipc::Channel<voice::News>,
) -> Result<voice::Heard, String> {
    tauri::async_runtime::spawn_blocking(move || {
        voice::listen(&media_types, with_guide, |x| _ = news.send(x))
    })
    .await
    .map_err(|e| map_err_frontend(e.into()))?
    .map_err(map_err_frontend)
}

#[tauri::command]
fn stop_listening() {
    voice::stop();
}

#[tauri::command]
async fn get_expiry(source_id: i64) -> Result<Option<i64>, String> {
    xtream::get_expiry(source_id)
        .await
        .map_err(map_err_frontend)
}

#[tauri::command]
fn get_vpn() -> vpn::Status {
    vpn::get_status()
}

#[tauri::command]
async fn add_vpn(app: AppHandle, path: std::path::PathBuf) -> Result<vpn::Status, String> {
    vpn::add(&app, path).await.map_err(map_err_frontend)?;
    Ok(vpn::get_status())
}

#[tauri::command]
async fn set_vpn_login(app: AppHandle, id: u32, username: String, password: String) -> Result<vpn::Status, String> {
    vpn::set_login(&app, id, &username, &password).await.map_err(map_err_frontend)?;
    Ok(vpn::get_status())
}

#[tauri::command]
async fn set_vpn(app: AppHandle, on: bool) -> Result<vpn::Status, String> {
    vpn::set_on(&app, on).await.map_err(map_err_frontend)?;
    Ok(vpn::get_status())
}

#[tauri::command]
async fn choose_vpn(app: AppHandle, id: u32) -> Result<vpn::Status, String> {
    vpn::choose(&app, id).await.map_err(map_err_frontend)?;
    Ok(vpn::get_status())
}

#[tauri::command]
async fn rename_vpn(id: u32, name: String) -> Result<vpn::Status, String> {
    vpn::rename(id, &name).map_err(map_err_frontend)?;
    Ok(vpn::get_status())
}

#[tauri::command]
async fn remove_vpn(app: AppHandle, id: u32) -> Result<vpn::Status, String> {
    vpn::remove(&app, id).await.map_err(map_err_frontend)?;
    Ok(vpn::get_status())
}

#[tauri::command]
async fn check_vpn() -> Result<vpn::Status, String> {
    vpn::check_location().await.map_err(map_err_frontend)?;
    Ok(vpn::get_status())
}
