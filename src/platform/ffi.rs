use std::ffi::c_void;

use objc2_core_foundation::{CGPoint, CGRect, CGSize};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub(super) fn CGPreflightScreenCaptureAccess() -> bool;
    pub(super) fn CGPreflightPostEventAccess() -> bool;
    pub(super) fn CGRequestPostEventAccess() -> bool;
    pub(super) fn CGEventCreateScrollWheelEvent2(
        source: *const c_void,
        units: u32,
        wheels: u32,
        wheel1: i32,
        wheel2: i32,
        wheel3: i32,
    ) -> *mut c_void;
    pub(super) fn CGEventSetLocation(event: *mut c_void, at: CGPoint);
    pub(super) fn CGEventPost(tap: u32, event: *mut c_void);
    pub(super) fn CGWarpMouseCursorPosition(to: CGPoint) -> i32;
    pub(super) fn CGMainDisplayID() -> u32;
    pub(super) fn CGDisplayBounds(display: u32) -> CGRect;
    pub(super) fn CGRequestScreenCaptureAccess() -> bool;
    pub(super) fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    pub(super) fn CGColorSpaceRelease(space: *mut c_void);
    pub(super) fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    pub(super) fn CGContextDrawImage(ctx: *mut c_void, rect: CGRect, image: *const c_void);
    pub(super) fn CGContextSetBlendMode(ctx: *mut c_void, mode: i32);
    pub(super) fn CGImageGetAlphaInfo(image: *const c_void) -> u32;
    pub(super) fn CGImageGetBitmapInfo(image: *const c_void) -> u32;
    pub(super) fn CGImageGetBitsPerComponent(image: *const c_void) -> usize;
    pub(super) fn CGImageGetBitsPerPixel(image: *const c_void) -> usize;
    pub(super) fn CGImageGetBytesPerRow(image: *const c_void) -> usize;
    pub(super) fn CGImageGetColorSpace(image: *const c_void) -> *const c_void;
    pub(super) fn CGImageGetDataProvider(image: *const c_void) -> *const c_void;
    pub(super) fn CGColorSpaceCopyName(space: *const c_void) -> *const c_void;
    pub(super) fn CGDataProviderCopyData(provider: *const c_void) -> *const c_void;
    pub(super) fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: *const c_void,
    ) -> *const c_void;
    pub(super) fn CGDataProviderRelease(provider: *const c_void);
    pub(super) fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
        provider: *const c_void,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> *const c_void;
    pub(super) fn CGContextRelease(ctx: *mut c_void);
    pub(super) fn CGImageGetWidth(image: *const c_void) -> usize;
    pub(super) fn CGImageGetHeight(image: *const c_void) -> usize;
    pub(super) fn CGBitmapContextCreateImage(ctx: *mut c_void) -> *const c_void;
    pub(super) fn CGImageRelease(image: *const c_void);
    pub(super) static kCGColorSpaceSRGB: *const c_void;
    pub(super) fn CGEventCreate(source: *const c_void) -> *mut c_void;
    pub(super) fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    pub(super) fn CGWindowLevelForKey(key: i32) -> i32;
    pub(super) fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const c_void;
    pub(super) fn CGRectMakeWithDictionaryRepresentation(dict: *const c_void, rect: *mut CGRect) -> bool;
    pub(super) static kCGWindowNumber: *const c_void;
    pub(super) static kCGWindowLayer: *const c_void;
    pub(super) static kCGWindowOwnerPID: *const c_void;
    pub(super) static kCGWindowBounds: *const c_void;
    pub(super) static kCGWindowAlpha: *const c_void;
    pub(super) static kCGWindowOwnerName: *const c_void;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    pub(super) fn CGImageDestinationCreateWithData(
        data: *const c_void,
        uti: *const c_void,
        count: usize,
        options: *const c_void,
    ) -> *const c_void;
    pub(super) fn CGImageDestinationAddImage(dest: *const c_void, image: *const c_void, properties: *const c_void);
    pub(super) fn CGImageDestinationFinalize(dest: *const c_void) -> bool;
    pub(super) static kCGImageDestinationLossyCompressionQuality: *const c_void;
    pub(super) static kCGImagePropertyDPIWidth: *const c_void;
    pub(super) static kCGImagePropertyDPIHeight: *const c_void;
    pub(super) fn CGImageSourceCreateWithData(data: *const c_void, options: *const c_void) -> *const c_void;
    pub(super) fn CGImageSourceCreateImageAtIndex(
        source: *const c_void,
        index: usize,
        options: *const c_void,
    ) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub(super) fn CFRelease(cf: *const c_void);
    pub(super) fn CFEqual(a: *const c_void, b: *const c_void) -> bool;
    pub(super) fn CFArrayGetCount(array: *const c_void) -> isize;
    pub(super) fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    pub(super) fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    pub(super) fn CFNumberGetValue(number: *const c_void, kind: isize, out: *mut c_void) -> bool;
    pub(super) fn CFDataCreateWithBytesNoCopy(
        alloc: *const c_void,
        bytes: *const u8,
        len: isize,
        deallocator: *const c_void,
    ) -> *const c_void;
    pub(super) static kCFAllocatorNull: *const c_void;
    pub(super) fn CFDataCreateMutable(alloc: *const c_void, capacity: isize) -> *const c_void;
    pub(super) fn CFDataGetLength(data: *const c_void) -> isize;
    pub(super) fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    pub(super) fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: bool,
    ) -> *const c_void;
    pub(super) fn CFNumberCreate(alloc: *const c_void, kind: isize, value: *const c_void) -> *const c_void;
    pub(super) fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    pub(super) static kCFTypeDictionaryKeyCallBacks: u8;
    pub(super) static kCFTypeDictionaryValueCallBacks: u8;
}

pub(super) const CF_NUMBER_I64: isize = 4;
pub(super) const CF_NUMBER_F64: isize = 6;

pub(super) fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect {
        origin: CGPoint { x, y },
        size: CGSize { width: w, height: h },
    }
}
