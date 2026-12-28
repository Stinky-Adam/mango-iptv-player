//! Only in development builds: opens the window on another virtual desktop, so that tests don't
//! get in the way. `MANGOIPTV_DESKTOP` has the id of that desktop.

use std::{ffi::c_void, ptr::null_mut, thread::sleep, time::Duration};

use anyhow::{Context, Result, bail};
use tauri::{PhysicalPosition, WebviewWindow};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    },
    UI::WindowsAndMessaging::{
        GW_HWNDNEXT, GetForegroundWindow, GetTopWindow, GetWindow, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    },
};
use windows_sys::core::{GUID, HRESULT};

const MANAGER: GUID = GUID::from_u128(0xaa509086_5ca9_4c25_8f95_589d3c07b48a);
const MANAGER_INTERFACE: GUID = GUID::from_u128(0xa5cd92ff_29be_454c_8d04_d82879fb3f1b);
/// Windows only knows the window a moment after it was shown.
const ATTEMPTS: u32 = 40;
const PAUSE: Duration = Duration::from_millis(25);

fn create_manager() -> Result<*mut c_void> {
    let mut manager: *mut c_void = null_mut();
    // SAFETY: only writes to `manager`.
    let created = unsafe {
        CoCreateInstance(
            &MANAGER,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &MANAGER_INTERFACE,
            &mut manager,
        )
    };
    if created < 0 || manager.is_null() {
        bail!("no desktops: {created:#x}");
    }
    Ok(manager)
}

/// The page asks for the focus when it has loaded. Gives it back to whatever the user was typing
/// in, until they come to the window's desktop and use it.
fn keep_focus_away(window: isize, used_before: isize) {
    std::thread::spawn(move || {
        let mut used = used_before;
        // SAFETY: plain calls on handles, which may be gone. The manager lives as long as the app.
        unsafe {
            CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32);
            let Ok(manager) = create_manager() else { return };
            let methods = &**(manager as *mut *const Methods);
            let is_here = |handle: HWND| {
                let mut on_current = 0;
                (methods.is_on_current)(manager, handle, &mut on_current) >= 0 && on_current != 0
            };
            // The app also has small windows of its own that nobody can see.
            let is_ours = |handle: HWND| {
                let mut process = 0;
                GetWindowThreadProcessId(handle, &mut process);
                process == std::process::id()
            };
            let is_usable = |handle: HWND| {
                is_here(handle)
                    && !is_ours(handle)
                    && IsWindowVisible(handle) != 0
                    && IsIconic(handle) == 0
                    && GetWindowTextLengthW(handle) > 0
            };
            loop {
                sleep(PAUSE);
                let focused = GetForegroundWindow() as isize;
                if is_here(window as HWND) {
                    if focused == window {
                        return;
                    }
                    continue;
                }
                if !is_ours(focused as HWND) {
                    if is_usable(focused as HWND) {
                        used = focused;
                    }
                    continue;
                }
                // The one in front on the user's desktop, if the last one has closed.
                let mut next = used as HWND;
                if !is_usable(next) {
                    next = GetTopWindow(null_mut());
                    while !next.is_null() && !is_usable(next) {
                        next = GetWindow(next, GW_HWNDNEXT);
                    }
                }
                let given = SetForegroundWindow(next);
                println!("[desktop] gave the focus back: {}", given != 0);
            }
        }
    });
}

/// `IVirtualDesktopManager`, in the order Windows has it.
#[repr(C)]
struct Methods {
    _query: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    is_on_current: unsafe extern "system" fn(*mut c_void, HWND, *mut i32) -> HRESULT,
    _get_id: usize,
    move_window: unsafe extern "system" fn(*mut c_void, HWND, *const GUID) -> HRESULT,
}

/// Shows the window there without giving it the focus. Returns false if no desktop was chosen.
pub fn show_there(window: &WebviewWindow) -> Result<bool> {
    let Ok(id) = std::env::var("MANGOIPTV_DESKTOP") else {
        return Ok(false);
    };
    let id = u128::from_str_radix(&id.replace('-', ""), 16).context("not a desktop")?;
    let handle = window.hwnd()?.0 as HWND;
    // Out of sight until it's on the right desktop.
    window.set_position(PhysicalPosition::new(-9000, -9000))?;
    // SAFETY: the window is ours, and the manager is released once and not used after that.
    unsafe {
        let used_before = GetForegroundWindow();
        // Not with ShowWindow: the app wouldn't know, and hides the window when it goes full screen.
        window.show()?;
        SetForegroundWindow(used_before);
        let manager = create_manager()?;
        let methods = &**(manager as *mut *const Methods);
        let desktop = GUID::from_u128(id);
        let mut result = -1;
        for _ in 0..ATTEMPTS {
            result = (methods.move_window)(manager, handle, &desktop);
            if result >= 0 {
                break;
            }
            sleep(PAUSE);
        }
        (methods.release)(manager);
        keep_focus_away(handle as isize, used_before as isize);
        if result < 0 {
            bail!("couldn't move to the desktop: {result:#x}");
        }
    }
    Ok(true)
}
