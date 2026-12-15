use std::sync::atomic::{AtomicBool, Ordering};

use super::ffi::*;
use super::screen::shareable_content;

pub fn has_capture_permission() -> bool {
    if GRANTED.load(Ordering::Relaxed) {
        return true;
    }
    let granted = unsafe { CGPreflightScreenCaptureAccess() };
    if granted {
        GRANTED.store(true, Ordering::Relaxed);
    }
    granted
}

static GRANTED: AtomicBool = AtomicBool::new(false);

pub fn capture_permission_lost() -> bool {
    GRANTED.store(false, Ordering::Relaxed);
    !has_capture_permission()
}

pub fn request_capture_permission() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

pub fn register_for_capture() {
    request_capture_permission();
    std::thread::spawn(|| {
        let _ = shareable_content();
    });
}

pub fn open_capture_settings() {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn();
}

pub fn can_post_events() -> bool {
    if unsafe { CGPreflightPostEventAccess() || CGRequestPostEventAccess() } {
        return true;
    }
    open_accessibility_settings();
    false
}

pub fn open_accessibility_settings() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}
