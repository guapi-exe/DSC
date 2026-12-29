//! Only monitor playback. Never fall back to a default recording device.
use super::Feed;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
pub(super) fn access(prompt: bool) -> i32 {
    unsafe extern "C" {
        fn dsc_audio_access(prompt: i32) -> i32;
    }
    unsafe { dsc_audio_access(i32::from(prompt)) }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn capture(feed: &mut Feed) {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn dsc_audio_open() -> *mut c_void;
        fn dsc_audio_read(session: *mut c_void, pcm: *mut i16, capacity: usize) -> i32;
        fn dsc_audio_close(session: *mut c_void);
    }
    // No Rust pointer outlives a synchronous native read, even on early exit.
    struct Session(*mut c_void);
    impl Drop for Session {
        fn drop(&mut self) {
            unsafe { dsc_audio_close(self.0) }
        }
    }
    #[cfg(target_os = "macos")]
    if access(false) != 1 {
        feed.denied();
        return;
    }
    let raw = unsafe { dsc_audio_open() };
    if raw.is_null() {
        return;
    }
    let session = Session(raw);
    let mut pcm = [0i16; 4096];
    let mut ready = false;
    let start = Instant::now();
    #[cfg(target_os = "macos")]
    let mut checked = start;
    while feed.running() {
        #[cfg(target_os = "macos")]
        if checked.elapsed() >= Duration::from_secs(1) {
            if access(false) != 1 {
                feed.denied();
                return;
            }
            checked = Instant::now();
        }
        let n = unsafe { dsc_audio_read(session.0, pcm.as_mut_ptr(), pcm.len()) };
        if n == -2 && start.elapsed() < Duration::from_secs(5) {
            continue;
        }
        if n == -3 {
            feed.denied();
            return;
        }
        if n < 0 || n as usize > pcm.len() || n % 2 != 0 {
            return;
        }
        if !ready {
            feed.ready();
            ready = true;
        }
        if n == 0 {
            feed.idle();
        } else {
            feed.push(&pcm[..n as usize]);
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn capture(_: &mut Feed) {}
