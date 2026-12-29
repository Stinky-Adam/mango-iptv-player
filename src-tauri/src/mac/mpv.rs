//! Talks to mpv directly, instead of through tauri-plugin-libmpv: that can only give mpv a window to draw in, which doesn't
//! work on a Mac. It has the same functions, so the rest of the app doesn't notice.

use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::PathBuf,
    ptr::null_mut,
    sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError, RwLock},
};

use anyhow::{Context, Result, anyhow, bail};
use indexmap::IndexMap;
use libloading::Library;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::AppHandle;

use super::{mac_video::Renderer, video_area};

const LIBRARY: &str = "libmpv.2.dylib";
/// Where Homebrew puts it, on new and old Macs.
const FOLDERS: [&str; 2] = ["/opt/homebrew/lib", "/usr/local/lib"];
/// These are about mpv's own window, and there is none.
const LEFT_OUT: [&str; 3] = ["wid", "vo", "force-window"];
const FORMAT_FLAG: c_int = 3;
const FORMAT_DOUBLE: c_int = 5;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpvConfig {
    #[serde(default)]
    pub initial_options: IndexMap<String, Value>,
}

pub type UpdateCallback = unsafe extern "C" fn(*mut c_void);

#[repr(C)]
pub struct Param {
    pub kind: c_int,
    pub data: *mut c_void,
}

macro_rules! functions {
    ($($name:ident: fn($($kind:ty),*) $(-> $result:ty)?;)*) => {
        /// mpv's own functions, as in its client.h and render.h.
        pub struct Functions {
            $(pub $name: unsafe extern "C" fn($($kind),*) $(-> $result)?,)*
            _library: Library,
        }

        impl Functions {
            fn load(library: Library) -> Result<Self> {
                // SAFETY: the types are those of mpv's headers, and the library stays loaded for as long as this exists.
                unsafe {
                    $(let $name = *library.get(concat!(stringify!($name), "\0").as_bytes())?;)*
                    Ok(Self { $($name,)* _library: library })
                }
            }
        }
    };
}

functions! {
    mpv_create: fn() -> *mut c_void;
    mpv_initialize: fn(*mut c_void) -> c_int;
    mpv_terminate_destroy: fn(*mut c_void);
    mpv_set_option_string: fn(*mut c_void, *const c_char, *const c_char) -> c_int;
    mpv_set_property_string: fn(*mut c_void, *const c_char, *const c_char) -> c_int;
    mpv_get_property_string: fn(*mut c_void, *const c_char) -> *mut c_char;
    mpv_get_property: fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int;
    mpv_command: fn(*mut c_void, *const *const c_char) -> c_int;
    mpv_error_string: fn(c_int) -> *const c_char;
    mpv_free: fn(*mut c_void);
    mpv_render_context_create: fn(*mut *mut c_void, *mut c_void, *mut Param) -> c_int;
    mpv_render_context_set_update_callback: fn(*mut c_void, Option<UpdateCallback>, *mut c_void);
    mpv_render_context_update: fn(*mut c_void) -> u64;
    mpv_render_context_render: fn(*mut c_void, *mut Param) -> c_int;
    mpv_render_context_report_swap: fn(*mut c_void);
    mpv_render_context_free: fn(*mut c_void);
}

/// Loads mpv the first time. The one that came with the app goes first.
pub fn functions() -> Result<&'static Functions> {
    static LOADED: OnceLock<Functions> = OnceLock::new();
    static LOADING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = LOADING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(loaded) = LOADED.get() {
        return Ok(loaded);
    }
    let own = std::env::current_exe().ok().and_then(|x| Some(x.parent()?.parent()?.join("Frameworks")));
    let path = own
        .into_iter()
        .chain(FOLDERS.map(PathBuf::from))
        .map(|folder| folder.join(LIBRARY))
        .find(|path| path.is_file())
        .context("mpv, which plays the video, isn't on this Mac")?;
    // SAFETY: loading mpv has no conditions of its own.
    let library = unsafe { Library::new(path) }.context("mpv can't be loaded")?;
    let loaded = Functions::load(library)?;
    Ok(LOADED.get_or_init(|| loaded))
}

pub fn check(code: c_int) -> Result<()> {
    if code >= 0 {
        return Ok(());
    }
    // SAFETY: mpv has a text for every number, which always stays there.
    let text = unsafe { CStr::from_ptr((functions()?.mpv_error_string)(code)) };
    Err(anyhow!("{}", text.to_string_lossy()))
}

struct Handle(*mut c_void);

// SAFETY: mpv allows its functions to be used from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

struct Instance {
    /// Empty once it's closed. Closing waits until nothing uses it.
    handle: RwLock<Option<Handle>>,
    renderer: Arc<Renderer>,
}

static INSTANCES: LazyLock<Mutex<HashMap<String, Arc<Instance>>>> = LazyLock::new(Mutex::default);

fn instances() -> std::sync::MutexGuard<'static, HashMap<String, Arc<Instance>>> {
    INSTANCES.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Mpv;

pub trait MpvExt {
    fn mpv(&self) -> &'static Mpv {
        &Mpv
    }
}

impl MpvExt for AppHandle {}

fn to_text(value: &Value) -> Result<CString> {
    Ok(CString::new(value.as_str().map_or_else(|| value.to_string(), str::to_string))?)
}

impl Mpv {
    pub fn init(&self, config: MpvConfig, label: &str) -> Result<()> {
        if instances().contains_key(label) {
            return Ok(());
        }
        let renderer = video_area::get_renderer(label).context("There is no room for the video")?;
        let mpv = functions()?;
        // SAFETY: mpv wants numbers written with a dot. Everything after that follows the order in its headers.
        let handle = unsafe {
            libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
            (mpv.mpv_create)()
        };
        if handle.is_null() {
            bail!("mpv can't be started");
        }
        let started = (|| {
            let own = [
                ("vo", json!("libmpv")),
                // A frame is given when it's due, so drawing it never has to wait.
                ("video-timing-offset", json!("0")),
            ];
            let own = own.iter().map(|(name, value)| (*name, value));
            let asked = config.initial_options.iter().map(|(name, value)| (name.as_str(), value));
            for (name, value) in asked.filter(|(name, _)| !LEFT_OUT.contains(name)).chain(own) {
                let (key, value) = (CString::new(name)?, to_text(value)?);
                check(unsafe { (mpv.mpv_set_option_string)(handle, key.as_ptr(), value.as_ptr()) })
                    .with_context(|| format!("mpv refuses {name}"))?;
            }
            // For tests: silent, but with the sound going the ordinary way, as the picture follows it.
            if cfg!(debug_assertions) && std::env::var_os("MANGOIPTV_MUTED").is_some() {
                check(unsafe { (mpv.mpv_set_option_string)(handle, c"af".as_ptr(), c"lavfi=[volume=0]".as_ptr()) })?;
            }
            check(unsafe { (mpv.mpv_initialize)(handle) })?;
            // Before anything is opened, as mpv otherwise goes on without a picture.
            renderer.start(handle)
        })();
        if let Err(e) = started {
            unsafe { (mpv.mpv_terminate_destroy)(handle) };
            return Err(e);
        }
        let instance = Instance { handle: RwLock::new(Some(Handle(handle))), renderer };
        instances().insert(label.to_string(), Arc::new(instance));
        Ok(())
    }

    /// Returns when it's really gone.
    pub fn destroy(&self, label: &str) -> Result<()> {
        let Some(instance) = instances().remove(label) else {
            return Ok(());
        };
        let handle = instance.handle.write().unwrap_or_else(PoisonError::into_inner).take();
        // mpv demands this order.
        instance.renderer.stop();
        if let Some(Handle(handle)) = handle {
            // SAFETY: nothing else has it anymore.
            unsafe { (functions()?.mpv_terminate_destroy)(handle) };
        }
        Ok(())
    }

    fn with<T>(&self, label: &str, work: impl FnOnce(&Functions, *mut c_void) -> Result<T>) -> Result<T> {
        let instance = instances().get(label).cloned().context("There is no player")?;
        let handle = instance.handle.read().unwrap_or_else(PoisonError::into_inner);
        work(functions()?, handle.as_ref().context("The player is closed")?.0)
    }

    pub fn command(&self, name: &str, args: &[Value], label: &str) -> Result<()> {
        let words = std::iter::once(Ok(CString::new(name)?)).chain(args.iter().map(to_text)).collect::<Result<Vec<_>>>()?;
        let list: Vec<_> = words.iter().map(|x| x.as_ptr()).chain([std::ptr::null()]).collect();
        // SAFETY: a list of texts that ends with an empty one.
        self.with(label, |mpv, handle| check(unsafe { (mpv.mpv_command)(handle, list.as_ptr()) }))
    }

    pub fn set_property(&self, name: &str, value: &Value, label: &str) -> Result<()> {
        if LEFT_OUT.contains(&name) {
            return Ok(());
        }
        let (name, value) = (CString::new(name)?, to_text(value)?);
        self.with(label, |mpv, handle| {
            check(unsafe { (mpv.mpv_set_property_string)(handle, name.as_ptr(), value.as_ptr()) })
        })
    }

    pub fn get_property(&self, name: String, format: String, label: &str) -> Result<Value> {
        let name = CString::new(name)?;
        self.with(label, |mpv, handle| {
            // SAFETY: mpv writes exactly the kind of value that is asked for.
            unsafe {
                match format.as_str() {
                    "string" => {
                        let text = (mpv.mpv_get_property_string)(handle, name.as_ptr());
                        if text.is_null() {
                            bail!("not available");
                        }
                        let value = json!(CStr::from_ptr(text).to_string_lossy());
                        (mpv.mpv_free)(text.cast());
                        Ok(value)
                    }
                    "double" => {
                        let mut number = 0_f64;
                        check((mpv.mpv_get_property)(handle, name.as_ptr(), FORMAT_DOUBLE, (&raw mut number).cast()))?;
                        Ok(json!(number))
                    }
                    "flag" => {
                        let mut flag: c_int = 0;
                        check((mpv.mpv_get_property)(handle, name.as_ptr(), FORMAT_FLAG, (&raw mut flag).cast()))?;
                        Ok(json!(flag != 0))
                    }
                    _ => bail!("unknown format"),
                }
            }
        })
    }
}

/// Makes what mpv draws with. The drawing context has to be in use.
pub fn create_render_context(handle: *mut c_void, params: &mut [Param]) -> Result<*mut c_void> {
    let mut context = null_mut();
    // SAFETY: the list ends with an empty one, and mpv only reads it now.
    check(unsafe { (functions()?.mpv_render_context_create)(&mut context, handle, params.as_mut_ptr()) })
        .context("mpv can't draw here")?;
    Ok(context)
}
