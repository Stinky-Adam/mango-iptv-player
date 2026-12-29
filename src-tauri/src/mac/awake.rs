//! Keeps the Mac from falling asleep by itself. Closing its lid, or choosing Sleep, still works.

use std::{
    ptr::null_mut,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    sync::LazyLock,
    time::Instant,
};

use objc2_core_foundation::CFString;

use crate::log::log;

/// In seconds. It ends by itself, so nothing can stay behind.
const LASTS: f64 = 90.0;
const AGAIN_AFTER: u32 = 30;

static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithDescription(
        kind: &CFString,
        name: &CFString,
        details: *mut CFString,
        reason: *mut CFString,
        folder: *mut CFString,
        seconds: f64,
        afterwards: &CFString,
        id: &mut u32,
    ) -> i32;
}

/// When it was asked for last, in seconds after `BEGAN`. Zero is never.
struct Asked(AtomicU32);

impl Asked {
    /// Often called, so it only does something now and then.
    fn ask(&self, kind: &str, name: &str) {
        let now = BEGAN.elapsed().as_secs() as u32 + 1;
        let last = self.0.load(Relaxed);
        if last != 0 && now - last < AGAIN_AFTER {
            return;
        }
        self.0.store(now, Relaxed);
        let mut id = 0;
        let (kind, name) = (CFString::from_str(kind), CFString::from_str(name));
        // SAFETY: the texts live until it returns, and the empty ones may be left out.
        let result = unsafe {
            IOPMAssertionCreateWithDescription(
                &kind,
                &name,
                null_mut(),
                null_mut(),
                null_mut(),
                LASTS,
                &CFString::from_static_str("TimeoutActionRelease"),
                &mut id,
            )
        };
        if result != 0 {
            log(format!("The Mac may fall asleep: {result}"));
        }
    }
}

/// Call for every picture of a video. The screen stays on too.
pub fn is_watched() {
    static ASKED: Asked = Asked(AtomicU32::new(0));
    ASKED.ask("PreventUserIdleDisplaySleep", "Mango IPTV Player is playing");
}

/// For something that has to be recorded. The screen may still go off.
pub fn has_to_record() {
    static ASKED: Asked = Asked(AtomicU32::new(0));
    ASKED.ask("PreventUserIdleSystemSleep", "Mango IPTV Player has to record");
}
