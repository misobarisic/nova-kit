//! Asks for the display's highest refresh rate while the UI moves.
//!
//! Android decides how fast to refresh a window that never says what it needs,
//! and some phones settle on 60 Hz. [`MotionRate`] tells movement (frames
//! drawn back to back) from the odd repaint; the application makes the request
//! when it says so and clears it soon after, so a still screen saves power.
use std::time::{Duration, Instant};

/// Frames further apart than this are separate repaints, not movement.
const FRAME_GAP: Duration = Duration::from_millis(50);
/// Back-to-back frames that count as movement.
const FRAMES: u32 = 3;
/// How long the screen has to be still before the request is cleared.
const STILL: Duration = Duration::from_millis(700);

/// Whether the UI is moving, from the frames it draws.
#[derive(Debug, Default)]
pub struct MotionRate {
    last: Option<Instant>,
    frames: u32,
    raised: bool,
}

impl MotionRate {
    /// A frame was drawn. `true` when movement just began: request the rate.
    pub fn frame(&mut self, now: Instant) -> bool {
        let follows = self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) <= FRAME_GAP);
        self.frames = if follows {
            self.frames.saturating_add(1)
        } else {
            1
        };
        self.last = Some(now);
        let begins = !self.raised && self.frames >= FRAMES;
        self.raised |= begins;
        begins
    }

    /// `true` once after movement ended: clear the request.
    pub fn settled(&mut self, now: Instant) -> bool {
        let ends = self.raised
            && self
                .last
                .is_none_or(|last| now.saturating_duration_since(last) >= STILL);
        if ends {
            self.raised = false;
        }
        ends
    }
}

/// The highest refresh rate the display offers at its current resolution, or
/// `None` when it cannot be read or is no more than the usual 60 Hz.
#[cfg(feature = "jni")]
pub fn highest() -> Option<f32> {
    use crate::context::with_app_context;
    use jni::objects::{JObject, JObjectArray, JValue};
    static HIGHEST: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    let rate = match HIGHEST.get() {
        Some(rate) => *rate,
        None => {
            let read = with_app_context(|env, context| {
                // SAFETY: the retained Application reference outlives the call.
                let context = unsafe { JObject::from_raw(context) };
                let name = env.new_string("display")?;
                let manager = env
                    .call_method(
                        &context,
                        "getSystemService",
                        "(Ljava/lang/String;)Ljava/lang/Object;",
                        &[JValue::Object(&name)],
                    )?
                    .l()?;
                let display = env
                    .call_method(
                        &manager,
                        "getDisplay",
                        "(I)Landroid/view/Display;",
                        &[JValue::Int(0)],
                    )?
                    .l()?;
                let mode = |env: &mut jni::JNIEnv, mode: &JObject| {
                    Ok::<_, jni::errors::Error>((
                        env.call_method(mode, "getPhysicalWidth", "()I", &[])?.i()?,
                        env.call_method(mode, "getPhysicalHeight", "()I", &[])?
                            .i()?,
                        env.call_method(mode, "getRefreshRate", "()F", &[])?.f()?,
                    ))
                };
                let current = env
                    .call_method(&display, "getMode", "()Landroid/view/Display$Mode;", &[])?
                    .l()?;
                let (width, height, mut highest) = mode(env, &current)?;
                let modes = JObjectArray::from(
                    env.call_method(
                        &display,
                        "getSupportedModes",
                        "()[Landroid/view/Display$Mode;",
                        &[],
                    )?
                    .l()?,
                );
                for index in 0..env.get_array_length(&modes)? {
                    let other = env.get_object_array_element(&modes, index)?;
                    let (w, h, rate) = mode(env, &other)?;
                    if (w, h) == (width, height) {
                        highest = highest.max(rate);
                    }
                    env.delete_local_ref(other)?;
                }
                Ok(highest)
            })?;
            *HIGHEST.get_or_init(|| read)
        }
    };
    (rate > 61.0).then_some(rate)
}

/// Request `rate` for the window's surface, or clear the request with `None`.
/// Only seamless changes are allowed, so the screen never blinks. Does nothing
/// below Android 11, which has no such call.
///
/// # Safety
/// `window` must be a live `ANativeWindow`.
#[cfg(target_os = "android")]
pub unsafe fn request(window: *mut std::ffi::c_void, rate: Option<f32>) {
    use std::ffi::{CStr, c_char, c_int, c_void};
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const RTLD_NOW: c_int = 2;
    // ANATIVEWINDOW_FRAME_RATE_COMPATIBILITY_DEFAULT, also what clears a
    // request, and ANATIVEWINDOW_CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS.
    const DEFAULT: i8 = 0;
    const SEAMLESS: i8 = 0;
    static SYMBOLS: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    // Looked up at run time: they are newer than the oldest supported Android,
    // where linking to them would keep the application from loading.
    let (with_strategy, plain) = *SYMBOLS.get_or_init(|| {
        // SAFETY: a system library that is never unloaded, and names that are
        // NUL-terminated.
        let library = unsafe { dlopen(c"libandroid.so".as_ptr(), RTLD_NOW) };
        let find = |name: &CStr| {
            if library.is_null() {
                0
            } else {
                unsafe { dlsym(library, name.as_ptr()) as usize }
            }
        };
        (
            find(c"ANativeWindow_setFrameRateWithChangeStrategy"),
            find(c"ANativeWindow_setFrameRate"),
        )
    });
    let rate = rate.unwrap_or(0.0);
    // SAFETY: the signatures are the NDK's, and the caller's window is live.
    unsafe {
        if with_strategy != 0 {
            let set: unsafe extern "C" fn(*mut c_void, f32, i8, i8) -> i32 =
                std::mem::transmute(with_strategy);
            set(window, rate, DEFAULT, SEAMLESS);
        } else if plain != 0 {
            let set: unsafe extern "C" fn(*mut c_void, f32, i8) -> i32 = std::mem::transmute(plain);
            set(window, rate, DEFAULT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_back_to_back_frames_raise_the_rate_and_stillness_clears_it() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut rate = MotionRate::default();
        // A clock repainting once a second is not movement.
        assert!((0..5).all(|second| !rate.frame(at(second * 1000))));
        assert!(!rate.settled(at(6000)));
        // Sixty frames a second are, and ask once.
        let asked = (0..60).filter(|n| rate.frame(at(10_000 + n * 16))).count();
        assert_eq!(asked, 1);
        assert!(!rate.settled(at(11_000)), "it only just stopped");
        assert!(rate.settled(at(12_000)));
        assert!(!rate.settled(at(13_000)), "it clears once");
        // The next movement asks again.
        assert!((0..3).any(|n| rate.frame(at(20_000 + n * 8))));
    }
}
