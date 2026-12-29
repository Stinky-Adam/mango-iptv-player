//! Where mpv draws: a layer of the Mac's own, behind the page. A thread of its own does the drawing, so a page that is busy
//! doesn't make the video stutter.

#![allow(deprecated, reason = "Apple prefers Metal, but mpv can only draw with OpenGL in someone else's window")]

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    ptr::null_mut,
    sync::{
        Arc, Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicPtr, Ordering::SeqCst},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Allocated, Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_core_foundation::CFTimeInterval;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
use objc2_core_video::CVTimeStamp;
use objc2_open_gl::{CGLContextObj, CGLPixelFormatObj};
use objc2_quartz_core::{CALayer, CAOpenGLLayer, CATransaction};

use super::mac_mpv::{Param, create_render_context, functions};

// From mpv's render.h
const API_TYPE: c_int = 1;
const OPENGL_INIT: c_int = 2;
const OPENGL_FBO: c_int = 3;
const FLIP_Y: c_int = 4;
const ADVANCED_CONTROL: c_int = 10;
const BLOCK_FOR_TARGET_TIME: c_int = 12;
const SKIP_RENDERING: c_int = 13;
const END: Param = Param { kind: 0, data: null_mut() };
const NEW_FRAME: u64 = 1;

/// How long after a resize the picture is drawn once more, if no new frame came in the second half of that time.
const LAST_REDRAW: Duration = Duration::from_millis(120);
/// Without a new frame for this long, it's paused.
const PAUSED: Duration = Duration::from_millis(200);

// From OpenGL's CGLTypes.h and gl.h
const DOUBLE_BUFFER: c_int = 5;
const ACCELERATED: c_int = 73;
const OFFLINE_RENDERERS: c_int = 96;
const PROFILE: c_int = 99;
const VERSION_3_2: c_int = 0x3200;
const GL_VIEWPORT: u32 = 0x0BA2;
const GL_FRAMEBUFFER: u32 = 0x8CA6;
const GL_COLOR: u32 = 0x4000;

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLChoosePixelFormat(wanted: *const c_int, format: *mut CGLPixelFormatObj, count: *mut c_int) -> c_int;
    fn CGLCreateContext(format: CGLPixelFormatObj, share: CGLContextObj, context: *mut CGLContextObj) -> c_int;
    fn CGLRetainPixelFormat(format: CGLPixelFormatObj) -> CGLPixelFormatObj;
    fn CGLReleasePixelFormat(format: CGLPixelFormatObj);
    fn CGLRetainContext(context: CGLContextObj) -> CGLContextObj;
    fn CGLReleaseContext(context: CGLContextObj);
    fn CGLSetCurrentContext(context: CGLContextObj) -> c_int;
    fn CGLLockContext(context: CGLContextObj) -> c_int;
    fn CGLUnlockContext(context: CGLContextObj) -> c_int;
    fn glGetIntegerv(name: u32, value: *mut c_int);
    fn glClearColor(red: f32, green: f32, blue: f32, alpha: f32);
    fn glClear(mask: u32);
    fn glFlush();
}

#[repr(C)]
struct OpenGlInit {
    get_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    data: *mut c_void,
}

#[repr(C)]
struct Target {
    fbo: c_int,
    width: c_int,
    height: c_int,
    format: c_int,
}

unsafe extern "C" fn get_address(_: *mut c_void, name: *const c_char) -> *mut c_void {
    static OPENGL: LazyLock<usize> = LazyLock::new(|| {
        let path = c"/System/Library/Frameworks/OpenGL.framework/OpenGL";
        // SAFETY: part of every Mac, and loaded already.
        unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY) as usize }
    });
    // SAFETY: mpv gives a name that ends with a zero.
    unsafe { libc::dlsym(*OPENGL as *mut c_void, CStr::from_ptr(name).as_ptr()) }
}

#[derive(Default)]
struct Signal {
    waiting: bool,
    /// The size changed, so what is there has to be drawn again, also when it's paused.
    redraw: bool,
    stop: bool,
}

/// How evenly the frames came, for development builds.
#[derive(Default)]
struct Figures {
    last: Option<Instant>,
    /// Between two new frames, in milliseconds.
    gaps: Vec<f64>,
    /// What drawing one took, in milliseconds.
    drawing: Vec<f64>,
    /// Frames that couldn't be shown, for example because the window is hidden.
    skipped: u32,
}

/// What draws the frames of one player. Whoever has OpenGL's lock may use mpv's drawing functions.
pub struct Renderer {
    format: CGLPixelFormatObj,
    context: CGLContextObj,
    /// mpv's side of it. Only changes under OpenGL's lock.
    drawing: AtomicPtr<c_void>,
    signal: Mutex<Signal>,
    changed: Condvar,
    layer: Mutex<Option<Shared>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    figures: Mutex<Figures>,
}

// SAFETY: OpenGL's things are only used under its own lock.
unsafe impl Send for Renderer {}
unsafe impl Sync for Renderer {}

/// A layer can be drawn from another thread, as long as only one does so at a time.
struct Shared(Retained<VideoLayer>);
unsafe impl Send for Shared {}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe extern "C" fn frame_ready(renderer: *mut c_void) {
    // SAFETY: `stop` takes this callback away before the renderer can disappear.
    unsafe { &*(renderer as *const Renderer) }.wake(false);
}

impl Renderer {
    pub fn new() -> Result<Arc<Self>> {
        let wanted = [PROFILE, VERSION_3_2, ACCELERATED, DOUBLE_BUFFER, OFFLINE_RENDERERS, 0];
        let (mut format, mut context, mut count) = (null_mut(), null_mut(), 0);
        // SAFETY: plain calls that fill in what they make.
        unsafe {
            if CGLChoosePixelFormat(wanted.as_ptr(), &mut format, &mut count) != 0 || format.is_null() {
                bail!("This Mac can't draw video");
            }
            if CGLCreateContext(format, null_mut(), &mut context) != 0 || context.is_null() {
                CGLReleasePixelFormat(format);
                bail!("This Mac can't draw video");
            }
        }
        Ok(Arc::new(Self {
            format,
            context,
            drawing: AtomicPtr::new(null_mut()),
            signal: Mutex::default(),
            changed: Condvar::new(),
            layer: Mutex::new(None),
            thread: Mutex::new(None),
            figures: Mutex::default(),
        }))
    }

    fn with_opengl<T>(&self, work: impl FnOnce() -> T) -> T {
        // SAFETY: the context lives as long as this. The same thread may lock it more than once.
        unsafe {
            CGLLockContext(self.context);
            CGLSetCurrentContext(self.context);
            let result = work();
            CGLUnlockContext(self.context);
            result
        }
    }

    /// Call after mpv has started and before it opens anything.
    pub fn start(self: &Arc<Self>, mpv: *mut c_void) -> Result<()> {
        let api = c"opengl";
        let mut init = OpenGlInit { get_address, data: null_mut() };
        let mut advanced: c_int = 1;
        let mut params = [
            Param { kind: API_TYPE, data: api.as_ptr().cast_mut().cast() },
            Param { kind: OPENGL_INIT, data: (&raw mut init).cast() },
            Param { kind: ADVANCED_CONTROL, data: (&raw mut advanced).cast() },
            END,
        ];
        let set_callback = functions()?.mpv_render_context_set_update_callback;
        self.with_opengl(|| {
            let drawing = create_render_context(mpv, &mut params)?;
            // SAFETY: just made, and `stop` takes the callback away.
            unsafe { set_callback(drawing, Some(frame_ready), Arc::as_ptr(self).cast_mut().cast()) };
            self.drawing.store(drawing, SeqCst);
            anyhow::Ok(())
        })?;
        let own = self.clone();
        *lock(&self.thread) = Some(std::thread::Builder::new().name("video".into()).spawn(move || own.run())?);
        Ok(())
    }

    /// Has to be done before mpv itself is closed.
    pub fn stop(&self) {
        let Ok(mpv) = functions() else { return };
        self.with_opengl(|| {
            let drawing = self.drawing.load(SeqCst);
            if !drawing.is_null() {
                // SAFETY: still there, as only this function removes it.
                unsafe { (mpv.mpv_render_context_set_update_callback)(drawing, None, null_mut()) };
            }
        });
        self.wake(true);
        if let Some(thread) = lock(&self.thread).take() {
            _ = thread.join();
        }
        self.with_opengl(|| {
            let drawing = self.drawing.swap(null_mut(), SeqCst);
            if !drawing.is_null() {
                // SAFETY: the drawing thread is gone, and the layer finds nothing from here on.
                unsafe { (mpv.mpv_render_context_free)(drawing) };
            }
        });
        *lock(&self.layer) = None;
    }

    fn wake(&self, stop: bool) {
        let mut signal = lock(&self.signal);
        signal.waiting = true;
        signal.stop |= stop;
        self.changed.notify_one();
    }

    /// The thread that draws. It never waits for mpv, or both could hang.
    fn run(&self) {
        // As important as what the user does. The Mac otherwise lets it wait behind other work.
        // SAFETY: only about this thread.
        unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
        let (mut last_frame, mut last_redraw): (Option<Instant>, Option<Instant>) = (None, None);
        loop {
            let mut redraw = {
                let mut signal = lock(&self.signal);
                while !signal.waiting {
                    let Some(at) = last_redraw else {
                        signal = self.changed.wait(signal).unwrap_or_else(PoisonError::into_inner);
                        continue;
                    };
                    let left = at.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    signal = self.changed.wait_timeout(signal, left).unwrap_or_else(PoisonError::into_inner).0;
                }
                signal.waiting = false;
                if signal.stop {
                    return;
                }
                std::mem::take(&mut signal.redraw)
            };
            // While it plays, the next frame has the new size anyway. Drawing the old one again in between made OpenGL get
            // stuck now and then, for up to 0.3 seconds.
            if redraw {
                last_redraw = Some(Instant::now() + LAST_REDRAW);
                redraw = last_frame.is_none_or(|x| x.elapsed() > PAUSED);
            } else if last_redraw.is_some_and(|x| x <= Instant::now()) {
                last_redraw = None;
                redraw = true;
            }
            autoreleasepool(|_| {
                if self.has_new_frame() {
                    self.show();
                    last_frame = Some(Instant::now());
                    last_redraw = last_redraw.filter(|x| *x > Instant::now() + LAST_REDRAW / 2);
                } else if redraw {
                    self.display();
                }
            });
        }
    }

    /// Only for the drawing thread.
    fn has_new_frame(&self) -> bool {
        let Ok(mpv) = functions() else { return false };
        // SAFETY: only `stop` removes it, after the drawing thread has ended.
        self.with_opengl(|| unsafe { (mpv.mpv_render_context_update)(self.drawing.load(SeqCst)) }) & NEW_FRAME != 0
    }

    fn display(&self) {
        if let Some(Shared(layer)) = &*lock(&self.layer) {
            layer.display();
            CATransaction::flush();
        }
    }

    fn redraw(&self) {
        let mut signal = lock(&self.signal);
        signal.waiting = true;
        signal.redraw = true;
        self.changed.notify_one();
    }

    fn show(&self) {
        let started = Instant::now();
        self.display();
        // The Mac may leave it out, for example when the window is hidden.
        let shown = !self.has_new_frame();
        if !shown {
            // Nobody can see it now. mpv would keep waiting for it to be drawn.
            let Ok(mpv) = functions() else { return };
            let (mut skip, mut no_wait): (c_int, c_int) = (1, 0);
            let mut params = [
                Param { kind: SKIP_RENDERING, data: (&raw mut skip).cast() },
                Param { kind: BLOCK_FOR_TARGET_TIME, data: (&raw mut no_wait).cast() },
                END,
            ];
            self.with_opengl(|| {
                let drawing = self.drawing.load(SeqCst);
                // SAFETY: as in `run`.
                unsafe {
                    (mpv.mpv_render_context_render)(drawing, params.as_mut_ptr());
                    (mpv.mpv_render_context_report_swap)(drawing);
                }
            });
        }
        crate::mac_awake::is_watched();
        if cfg!(debug_assertions) {
            let mut figures = lock(&self.figures);
            if let Some(last) = figures.last.replace(started) {
                figures.gaps.push((started - last).as_secs_f64() * 1000.0);
            }
            figures.drawing.push(started.elapsed().as_secs_f64() * 1000.0);
            figures.skipped += u32::from(!shown);
        }
    }

    /// Only on the drawing thread, see `display_now`.
    fn draw(&self) {
        let (mut view, mut fbo) = ([0; 4], 0);
        // SAFETY: the Mac has made the context ready. These only read numbers.
        unsafe {
            glGetIntegerv(GL_VIEWPORT, view.as_mut_ptr());
            glGetIntegerv(GL_FRAMEBUFFER, &mut fbo);
        }
        let drawing = self.drawing.load(SeqCst);
        let Some(mpv) = functions().ok().filter(|_| !drawing.is_null()) else {
            // SAFETY: plain calls.
            unsafe {
                glClearColor(0.0, 0.0, 0.0, 1.0);
                glClear(GL_COLOR);
                glFlush();
            }
            return;
        };
        let mut target = Target { fbo, width: view[2], height: view[3], format: 0 };
        let (mut flip, mut no_wait): (c_int, c_int) = (1, 0);
        let mut params = [
            Param { kind: OPENGL_FBO, data: (&raw mut target).cast() },
            Param { kind: FLIP_Y, data: (&raw mut flip).cast() },
            Param { kind: BLOCK_FOR_TARGET_TIME, data: (&raw mut no_wait).cast() },
            END,
        ];
        // SAFETY: under OpenGL's lock, so `stop` can't remove it meanwhile.
        unsafe {
            (mpv.mpv_render_context_render)(drawing, params.as_mut_ptr());
            glFlush();
            // Every time: mpv otherwise waits 0.2 seconds for it.
            (mpv.mpv_render_context_report_swap)(drawing);
        }
    }

    /// Only call this on the main thread.
    pub fn create_layer(self: &Arc<Self>) -> Retained<VideoLayer> {
        let layer = VideoLayer::alloc().set_ivars(self.clone());
        // SAFETY: the ordinary way to make one.
        let layer: Retained<VideoLayer> = unsafe { msg_send![super(layer), init] };
        layer.setAsynchronous(false);
        layer.setOpaque(true);
        layer.setNeedsDisplayOnBoundsChange(true);
        // Without this, the wide colours of a Mac's screen make everything too bright.
        // SAFETY: a name that the Mac itself has.
        layer.setColorspace(CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).as_deref());
        *lock(&self.layer) = Some(Shared(layer.clone()));
        layer
    }

    /// How evenly the frames came since the last time this was asked.
    #[cfg(debug_assertions)]
    pub fn get_figures(&self) -> String {
        let mut figures = lock(&self.figures);
        let last = figures.last;
        let Figures { mut gaps, mut drawing, skipped, .. } = std::mem::replace(&mut *figures, Figures { last, ..Default::default() });
        drop(figures);
        let describe = |values: &mut Vec<f64>| {
            values.sort_by(f64::total_cmp);
            let at = |share: f64| values.get(((values.len() as f64 - 1.0) * share).max(0.0) as usize).copied().unwrap_or_default();
            format!("median={:.1} p95={:.1} p99={:.1} max={:.1}", at(0.5), at(0.95), at(0.99), at(1.0))
        };
        let frames = drawing.len();
        format!("frames={frames} hidden={skipped} gap_ms[{}] draw_ms[{}]", describe(&mut gaps), describe(&mut drawing))
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: made in `new`. Layers have their own hold on them.
        unsafe {
            CGLReleaseContext(self.context);
            CGLReleasePixelFormat(self.format);
        }
    }
}

fn copy_layer(this: Allocated<VideoLayer>, layer: &AnyObject) -> Option<Retained<VideoLayer>> {
    let this = this.set_ivars(layer.downcast_ref::<VideoLayer>()?.ivars().clone());
    // SAFETY: what this method is for.
    unsafe { msg_send![super(this), initWithLayer: layer] }
}

define_class!(
    // SAFETY: nothing special is needed of a class below this one, and it does nothing when it goes.
    #[unsafe(super(CAOpenGLLayer, CALayer, objc2::runtime::NSObject))]
    #[name = "MangoVideoLayer"]
    #[ivars = Arc<Renderer>]
    pub struct VideoLayer;

    impl VideoLayer {
        /// The Mac makes copies of a layer for itself.
        #[unsafe(method_id(initWithLayer:))]
        fn init_with_layer(this: Allocated<Self>, layer: &AnyObject) -> Option<Retained<Self>> {
            copy_layer(this, layer)
        }

        #[unsafe(method(copyCGLPixelFormatForDisplayMask:))]
        fn copy_format(&self, _mask: u32) -> CGLPixelFormatObj {
            unsafe { CGLRetainPixelFormat(self.ivars().format) }
        }

        #[unsafe(method(copyCGLContextForPixelFormat:))]
        fn copy_context(&self, _format: CGLPixelFormatObj) -> CGLContextObj {
            unsafe { CGLRetainContext(self.ivars().context) }
        }

        /// The main thread asks for this at every step of a resize. It leaves that to the drawing thread, see
        /// `run`, and stretches the last picture for a moment.
        #[unsafe(method(display))]
        fn display_now(&self) {
            // SAFETY: only asks which thread this is.
            if unsafe { libc::pthread_main_np() } == 1 {
                self.ivars().redraw();
            } else {
                // SAFETY: what this method normally does.
                unsafe { msg_send![super(self), display] }
            }
        }

        #[unsafe(method(drawInCGLContext:pixelFormat:forLayerTime:displayTime:))]
        fn draw_now(&self, _: CGLContextObj, _: CGLPixelFormatObj, _: CFTimeInterval, _: *const CVTimeStamp) {
            let renderer = self.ivars();
            renderer.with_opengl(|| renderer.draw());
        }
    }
);
