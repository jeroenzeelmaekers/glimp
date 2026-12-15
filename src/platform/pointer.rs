use objc2_core_foundation::CGPoint;

use super::ffi::*;

pub fn pointer_location() -> (f64, f64) {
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

pub fn move_pointer(at: (f64, f64)) {
    unsafe { CGWarpMouseCursorPosition(CGPoint { x: at.0, y: at.1 }) };
}

pub fn scroll_down(at: (f64, f64), points: i32) {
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
