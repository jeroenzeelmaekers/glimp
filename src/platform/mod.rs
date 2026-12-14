//! Everything that talks to macOS directly, one module per thing it is asked for:
//!
//! - `screen`: capture (ScreenCaptureKit), the displays and the windows on them
//! - `permission`: the Screen Recording and Accessibility permissions
//! - `image`: decoding and encoding images (ImageIO)
//! - `pointer`: the pointer's position, and scrolling for the user
//! - `appearance`: system colours and menu symbols (AppKit)
//! - `paths`: the folders Glimp reads and writes
//!
//! What is left here is too small for a module of its own: the pasteboard, the clock and two
//! helpers for worker threads. `ffi` holds the C declarations the others share.

#![allow(unsafe_code)]

pub mod appearance;
mod ffi;
pub mod image;
pub mod paths;
pub mod permission;
pub mod pointer;
pub mod screen;

use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG};
use objc2_foundation::NSData;

/// Runs `work` inside an autorelease pool. Worker threads have none of their own, so the
/// objects AppKit and ScreenCaptureKit hand back autoreleased would otherwise live until the
/// thread ends, and Rune keeps its task threads.
pub fn pooled<T>(work: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| work())
}

/// ScreenCaptureKit's objects are documented as safe to hand between threads; `Retained` just
/// doesn't know it.
pub(crate) struct SendPtr<T>(pub T);
// SAFETY: see above; each value is moved to exactly one receiving thread.
unsafe impl<T> Send for SendPtr<T> {}

/// Puts PNG bytes on the general pasteboard. Call on the app thread.
pub fn copy_png(png: &[u8]) -> bool {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    // SAFETY: the pasteboard type constant is a valid static string.
    pb.setData_forType(Some(&NSData::with_bytes(png)), unsafe { NSPasteboardTypePNG })
}

/// Local time as `2026-12-14 at 15.42.10`, the way macOS names its own screenshots.
pub fn timestamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as libc::time_t;
    // SAFETY: `localtime_r` fills the zeroed `tm` it is given and touches nothing else.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    format!(
        "{:04}-{:02}-{:02} at {:02}.{:02}.{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// Local time as `15.42`, for a capture's title.
pub fn clock_time() -> String {
    timestamp().rsplit(" at ").next().map_or_else(String::new, |t| t.rsplit_once('.').map_or(t, |(hm, _)| hm).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_has_the_macos_shape() {
        let t = timestamp();
        assert_eq!(t.len(), "2026-12-14 at 15.42.10".len(), "{t}");
        assert!(t.contains(" at "));
    }
}
