//! The pointer: where it is, moving it, and scrolling what is under it.

use objc2_core_foundation::CGPoint;

use super::ffi::*;

/// The pointer's position in global points (top-left origin).
pub fn pointer_location() -> (f64, f64) {
    // SAFETY: a null source is documented; the event is released after its location is read.
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return (0.0, 0.0);
        }
        let p = CGEventGetLocation(event);
        CFRelease(event);
        (p.x, p.y)
    }
}

/// Puts the pointer at `at` (global points): a scroll goes to the window under the pointer.
pub fn move_pointer(at: (f64, f64)) {
    // SAFETY: a plain C call; a point off every display is clamped by the system.
    unsafe { CGWarpMouseCursorPosition(CGPoint { x: at.0, y: at.1 }) };
}

/// Scrolls what is under `at` (global points) down by `points`, as a turn of the wheel would.
/// The event carries its place, which puts the pointer there too: while these keep coming the
/// pointer stays at `at`, and so over what is being scrolled.
pub fn scroll_down(at: (f64, f64), points: i32) {
    // SAFETY: a null source is documented; the event is released once posted. Units 0 are
    // pixels (`kCGScrollEventUnitPixel`) and tap 0 is the HID tap, where real input arrives.
    unsafe {
        let event = CGEventCreateScrollWheelEvent2(std::ptr::null(), 0, 1, -points, 0, 0);
        if event.is_null() {
            return;
        }
        CGEventSetLocation(event, CGPoint { x: at.0, y: at.1 });
        CGEventPost(0, event);
        CFRelease(event);
    }
}
