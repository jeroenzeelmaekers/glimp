//! The two permissions Glimp needs: Screen & System Audio Recording, to capture, and
//! Accessibility, to scroll a window for the user.

use std::sync::atomic::{AtomicBool, Ordering};

use super::ffi::*;
use super::screen::shareable_content;

/// Whether the user has granted Screen & System Audio Recording to this app (or to the
/// terminal it was launched from).
///
/// The system's answer costs a round trip to its privacy daemon (15–20 ms), which every
/// shortcut press would wait for, so a yes is remembered: access can only be taken away in
/// System Settings, and a capture that then fails asks again (`capture_permission_lost`).
pub fn has_capture_permission() -> bool {
    if GRANTED.load(Ordering::Relaxed) {
        return true;
    }
    // SAFETY: takes no arguments, callable from any thread.
    let granted = unsafe { CGPreflightScreenCaptureAccess() };
    if granted {
        GRANTED.store(true, Ordering::Relaxed);
    }
    granted
}

static GRANTED: AtomicBool = AtomicBool::new(false);

/// After a capture failed: whether that was because access was taken away since it was last
/// checked. Forgets the remembered yes, so the next capture asks the system again.
pub fn capture_permission_lost() -> bool {
    GRANTED.store(false, Ordering::Relaxed);
    !has_capture_permission()
}

/// Shows the system prompt the first time; afterwards returns the current answer.
pub fn request_capture_permission() -> bool {
    // SAFETY: takes no arguments, callable from any thread.
    unsafe { CGRequestScreenCaptureAccess() }
}

/// Asks for Screen Recording access the way macOS lists an app under Privacy & Security: the
/// CoreGraphics request, which shows the system's prompt once, and a ScreenCaptureKit query,
/// which is what puts the app in that list on recent macOS. The query blocks briefly, so it runs
/// on a worker. Call from the main thread.
pub fn register_for_capture() {
    request_capture_permission();
    std::thread::spawn(|| {
        let _ = shareable_content();
    });
}

/// Opens System Settings at Privacy & Security → Screen & System Audio Recording.
pub fn open_capture_settings() {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn();
}

/// Whether Glimp may send input to other apps (Privacy & Security › Accessibility), which
/// scrolling a window for the user needs. When it isn't allowed yet this asks for it, which
/// is what adds Glimp to that list (the system also shows its own prompt, the first time
/// only), and opens the list, where it is switched on.
pub fn can_post_events() -> bool {
    // SAFETY: plain C calls with no arguments.
    if unsafe { CGPreflightPostEventAccess() || CGRequestPostEventAccess() } {
        return true;
    }
    open_accessibility_settings();
    false
}

/// Opens System Settings at Privacy & Security › Accessibility.
pub fn open_accessibility_settings() {
    let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility").spawn();
}
