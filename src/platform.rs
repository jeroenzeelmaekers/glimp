//! Everything that talks to macOS directly: screen capture (ScreenCaptureKit), the screen
//! recording permission, the pasteboard and a few small system reads.
//!
//! Capture calls block on ScreenCaptureKit's completion handlers, so call them from a worker
//! thread, never from the app thread.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAccessibilityHighContrastAqua, NSAppearanceNameAccessibilityHighContrastDarkAqua,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSColorSpace, NSPasteboard, NSPasteboardTypePNG,
};
use objc2_core_foundation::{CFString, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSData, NSError};
use objc2_screen_capture_kit::{
    SCCaptureResolutionType, SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow,
};

use crate::shot::Shot;

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(8);

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestPostEventAccess() -> bool;
    fn CGEventCreateScrollWheelEvent2(source: *const c_void, units: u32, wheels: u32, wheel1: i32, wheel2: i32, wheel3: i32) -> *mut c_void;
    fn CGEventSetLocation(event: *mut c_void, at: CGPoint);
    fn CGEventPost(tap: u32, event: *mut c_void);
    fn CGWarpMouseCursorPosition(to: CGPoint) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    fn CGContextDrawImage(ctx: *mut c_void, rect: CGRect, image: *const c_void);
    fn CGContextSetBlendMode(ctx: *mut c_void, mode: i32);
    fn CGImageGetAlphaInfo(image: *const c_void) -> u32;
    fn CGImageGetBitmapInfo(image: *const c_void) -> u32;
    fn CGImageGetBitsPerComponent(image: *const c_void) -> usize;
    fn CGImageGetBitsPerPixel(image: *const c_void) -> usize;
    fn CGImageGetBytesPerRow(image: *const c_void) -> usize;
    fn CGImageGetColorSpace(image: *const c_void) -> *const c_void;
    fn CGImageGetDataProvider(image: *const c_void) -> *const c_void;
    fn CGColorSpaceCopyName(space: *const c_void) -> *const c_void;
    fn CGDataProviderCopyData(provider: *const c_void) -> *const c_void;
    fn CGDataProviderCreateWithData(info: *mut c_void, data: *const c_void, size: usize, release: *const c_void) -> *const c_void;
    fn CGDataProviderRelease(provider: *const c_void);
    fn CGImageCreate(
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
    fn CGContextRelease(ctx: *mut c_void);
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
    fn CGBitmapContextCreateImage(ctx: *mut c_void) -> *const c_void;
    fn CGImageRelease(image: *const c_void);
    static kCGColorSpaceSRGB: *const c_void;
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const c_void;
    fn CGRectMakeWithDictionaryRepresentation(dict: *const c_void, rect: *mut CGRect) -> bool;
    static kCGWindowNumber: *const c_void;
    static kCGWindowLayer: *const c_void;
    static kCGWindowOwnerPID: *const c_void;
    static kCGWindowBounds: *const c_void;
    static kCGWindowAlpha: *const c_void;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithData(data: *const c_void, uti: *const c_void, count: usize, options: *const c_void) -> *const c_void;
    fn CGImageDestinationAddImage(dest: *const c_void, image: *const c_void, properties: *const c_void);
    fn CGImageDestinationFinalize(dest: *const c_void) -> bool;
    static kCGImageDestinationLossyCompressionQuality: *const c_void;
    static kCGImagePropertyDPIWidth: *const c_void;
    static kCGImagePropertyDPIHeight: *const c_void;
    fn CGImageSourceCreateWithData(data: *const c_void, options: *const c_void) -> *const c_void;
    fn CGImageSourceCreateImageAtIndex(source: *const c_void, index: usize, options: *const c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFEqual(a: *const c_void, b: *const c_void) -> bool;
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, kind: isize, out: *mut c_void) -> bool;
    fn CFDataCreateWithBytesNoCopy(alloc: *const c_void, bytes: *const u8, len: isize, deallocator: *const c_void) -> *const c_void;
    static kCFAllocatorNull: *const c_void;
    fn CFDataCreateMutable(alloc: *const c_void, capacity: isize) -> *const c_void;
    fn CFDataGetLength(data: *const c_void) -> isize;
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFStringCreateWithBytes(alloc: *const c_void, bytes: *const u8, len: isize, encoding: u32, external: bool) -> *const c_void;
    fn CFNumberCreate(alloc: *const c_void, kind: isize, value: *const c_void) -> *const c_void;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
}

/// `kCFNumberSInt64Type` and `kCFNumberFloat64Type`.
const CF_NUMBER_I64: isize = 4;
const CF_NUMBER_F64: isize = 6;
/// `kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements`.
const WINDOW_LIST_ON_SCREEN: u32 = 1 | 16;

/// `kCGImageAlphaPremultipliedLast`: RGBA byte order, premultiplied.
const ALPHA_PREMULTIPLIED_LAST: u32 = 1;
/// `kCGImageAlphaNone`, `kCGImageAlphaNoneSkipLast` and `kCGImageAlphaNoneSkipFirst`: an image
/// that says it has no transparency.
const ALPHA_NONE: [u32; 3] = [0, 5, 6];
const ALPHA_NONE_SKIP_LAST: u32 = 5;
/// `kCGBlendModeCopy`: the source replaces the destination, with no compositing to do.
const BLEND_COPY: i32 = 17;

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

/// The `.app` bundle Glimp is running from, when it is running from one.
pub fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// Opens System Settings at Privacy & Security → Screen & System Audio Recording.
pub fn open_capture_settings() {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn();
}

fn error_text(err: *mut NSError) -> String {
    if err.is_null() {
        return "no image was returned".into();
    }
    // SAFETY: a non-null `NSError*` handed to a completion handler is valid for its duration.
    unsafe { (*err).localizedDescription().to_string() }
}

/// What ScreenCaptureKit can capture right now: every display and window, on screen or not,
/// so this app's own hidden overlays are in it too. Blocks.
fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        // SAFETY: a non-null content pointer is a valid object; retaining keeps it past the handler.
        let res = unsafe { Retained::retain(content) }.ok_or_else(|| error_text(err));
        let _ = tx.send(res.map(SendPtr));
    });
    // SAFETY: the block matches the selector's signature and is copied by the callee.
    unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false, false, &block) };
    rx.recv_timeout(CAPTURE_TIMEOUT).map_err(|_| "timed out asking macOS what can be captured".to_string())?.map(|p| p.0)
}

/// The last answer to "what can be captured". Asking costs 10–30 ms, and more when the system
/// has been idle, which a capture would otherwise spend between the release of the drag and the
/// screenshot. A capture uses this instead whenever it still describes what the capture needs
/// (`Plan::from`), and asks again only when it doesn't.
static LISTING: Mutex<Option<SendPtr<Retained<SCShareableContent>>>> = Mutex::new(None);

fn listing() -> Option<Retained<SCShareableContent>> {
    LISTING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|l| l.0.clone())
}

/// Runs `work` inside an autorelease pool. Worker threads have none of their own, so the
/// objects AppKit and ScreenCaptureKit hand back autoreleased would otherwise live until the
/// thread ends, and Rune keeps its task threads.
pub fn pooled<T>(work: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| work())
}

/// Asks macOS again what can be captured and keeps the answer for the captures that follow.
/// Blocks, so call it from a worker: when the app starts, when a pick begins (the answer is
/// back long before the drag ends) and after each capture.
pub fn refresh_listing() -> Result<(), String> {
    pooled(|| relist().map(|_| ()))
}

fn relist() -> Result<Retained<SCShareableContent>, String> {
    let content = shareable_content()?;
    crate::trace::mark("  listed what can be captured");
    *LISTING.lock().unwrap_or_else(|e| e.into_inner()) = Some(SendPtr(content.clone()));
    Ok(content)
}

/// What is on screen now that a capture has to know about.
#[derive(Default)]
pub(crate) struct Census {
    /// This app's overlay windows (the pickers, thumbnails and toast, which float above
    /// ordinary windows): what a display capture has to leave out. Its Settings and editor
    /// windows are ordinary windows at layer 0 and are captured like any other app's.
    pub own: Vec<u32>,
    /// The menu bars, in global points: one per display, none where it is hidden.
    pub menu_bars: Vec<[f64; 4]>,
    /// The dots macOS puts at the end of a menu bar while, and for a couple of seconds after,
    /// the screen is captured, with where they are. They are windows of their own, so a
    /// capture can leave them out; a second capture soon after a first would otherwise show
    /// the first's.
    pub indicators: Vec<(u32, [f64; 4])>,
}

/// `kCGMainMenuWindowLevel`, where a menu bar's window is.
const MENU_BAR_LAYER: i64 = 24;
/// The system's status indicators sit just under `kCGMaximumWindowLevel` and are small.
const INDICATOR_LAYER: i64 = 2_147_483_600;
const INDICATOR_SIDE: f64 = 64.0;

pub(crate) fn census() -> Census {
    let pid = std::process::id() as i64;
    let mut census = Census::default();
    each_window_on_screen(|id, layer, owner, _, r| {
        let bounds = [r.origin.x, r.origin.y, r.size.width, r.size.height];
        if layer > 0 && owner == pid {
            census.own.push(id);
        } else if layer == MENU_BAR_LAYER && r.size.width > 0.0 && r.size.height > 0.0 {
            census.menu_bars.push(bounds);
        } else if layer >= INDICATOR_LAYER && r.size.width <= INDICATOR_SIDE && r.size.height <= INDICATOR_SIDE && r.size.width > 0.0 {
            census.indicators.push((id, bounds));
        }
    });
    census
}

/// Whether two rectangles (`[x, y, w, h]`) share any area.
pub(crate) fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// What can be captured, from the kept listing when every window in `own` is in it, asked for
/// again otherwise. Blocks when it asks.
pub(crate) fn listing_with(own: &[u32]) -> Result<Retained<SCShareableContent>, String> {
    // SAFETY: plain property reads on valid objects.
    let has_all = |content: &SCShareableContent| {
        let ids: Vec<u32> = unsafe { content.windows() }.iter().map(|w| unsafe { w.windowID() }).collect();
        own.iter().all(|id| ids.contains(id))
    };
    match listing().filter(|content| has_all(content)) {
        Some(content) => Ok(content),
        None => relist(),
    }
}

/// What can be captured, asked for now and kept. Blocks.
pub(crate) fn listing_again() -> Result<Retained<SCShareableContent>, String> {
    relist()
}

/// A display's rectangle in global points now; empty when `display` is no longer one.
pub(crate) fn display_bounds(display: u32) -> [f64; 4] {
    // SAFETY: a plain C call; an id that is no longer a display gives an empty rectangle.
    let r = unsafe { CGDisplayBounds(display) };
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

/// What a display capture needs from a listing: the display that holds most of `area`, and the
/// listing's entries for the windows to leave out: this app's overlays that are on screen, and
/// any of the system's capture indicators inside the area.
struct Plan {
    display: Retained<SCDisplay>,
    frame: CGRect,
    excluded: Vec<Retained<SCWindow>>,
}

impl Plan {
    /// `None` when `content` can't be trusted for this capture: it has no display under `area`,
    /// its display has moved or changed size since, or a window to leave out was made after it
    /// was listed. The caller then lists again. An indicator the system doesn't list at all
    /// can't be left out; `lenient` accepts that, for the listing just asked for.
    fn from(content: &SCShareableContent, area: [f64; 4], census: &Census, lenient: bool) -> Option<Plan> {
        // SAFETY: plain property reads on valid objects, here and below.
        let displays = unsafe { content.displays() };
        let overlap = |d: &SCDisplay| {
            let f = unsafe { d.frame() };
            let w = (area[0] + area[2]).min(f.origin.x + f.size.width) - area[0].max(f.origin.x);
            let h = (area[1] + area[3]).min(f.origin.y + f.size.height) - area[1].max(f.origin.y);
            w.max(0.0) * h.max(0.0)
        };
        let display = displays.iter().max_by(|a, b| overlap(a).total_cmp(&overlap(b))).filter(|d| overlap(d) > 0.0)?;
        let frame = unsafe { display.frame() };
        if display_bounds(unsafe { display.displayID() }) != [frame.origin.x, frame.origin.y, frame.size.width, frame.size.height] {
            return None;
        }
        let indicators: Vec<u32> = census.indicators.iter().filter(|(_, at)| overlaps(*at, area)).map(|(id, _)| *id).collect();
        let (mut own, mut dots) = (0, 0);
        let excluded: Vec<Retained<SCWindow>> = unsafe { content.windows() }
            .iter()
            .filter(|w| {
                let id = unsafe { w.windowID() };
                let (is_own, is_dot) = (census.own.contains(&id), indicators.contains(&id));
                own += is_own as usize;
                dots += is_dot as usize;
                is_own || is_dot
            })
            .collect();
        (own == census.own.len() && (lenient || dots == indicators.len())).then_some(Plan { display, frame, excluded })
    }
}

/// For `--bench`: one query of what can be captured.
pub fn bench_content_query() -> bool {
    shareable_content().is_ok()
}

/// For `--bench`: forget the kept listing, so the next capture asks for one as the first does.
pub fn bench_forget_listing() {
    *LISTING.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The main display's rectangle in global points.
pub fn main_display_bounds() -> [f64; 4] {
    // SAFETY: plain C calls with no arguments to validate.
    let r = unsafe { CGDisplayBounds(CGMainDisplayID()) };
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

/// ScreenCaptureKit's objects are documented as safe to hand between threads; `Retained` just
/// doesn't know it.
pub(crate) struct SendPtr<T>(pub T);
// SAFETY: see above; each value is moved to exactly one receiving thread.
unsafe impl<T> Send for SendPtr<T> {}

fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect { origin: CGPoint { x, y }, size: CGSize { width: w, height: h } }
}

/// Captures `[x, y, w, h]` (global points, top-left origin, as `CGDisplayBounds`) from the
/// display that holds most of it, leaving out this app's own windows. Blocks.
pub fn capture_rect(area: [f64; 4]) -> Result<Shot, String> {
    let census = census();
    let plan = match listing().and_then(|content| Plan::from(&content, area, &census, false)) {
        Some(plan) => plan,
        None => Plan::from(&*relist()?, area, &census, true).ok_or("the selection is not on any display")?,
    };
    let (display, frame) = (plan.display, plan.frame);
    let excluded = NSArray::from_retained_slice(&plan.excluded);
    // SAFETY: designated initializer with valid arguments.
    let filter = unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &excluded) };
    // SAFETY: plain property read.
    let scale = unsafe { filter.pointPixelScale() } as f64;
    let scale = if scale > 0.0 { scale } else { 1.0 };

    // Clamp to the display, then snap to whole device pixels.
    let x0 = (area[0].max(frame.origin.x) - frame.origin.x) * scale;
    let y0 = (area[1].max(frame.origin.y) - frame.origin.y) * scale;
    let x1 = ((area[0] + area[2]).min(frame.origin.x + frame.size.width) - frame.origin.x) * scale;
    let y1 = ((area[1] + area[3]).min(frame.origin.y + frame.size.height) - frame.origin.y) * scale;
    let (px, py) = (x0.round(), y0.round());
    let (pw, ph) = ((x1.round() - px).max(1.0), (y1.round() - py).max(1.0));

    // SAFETY: `new` and the setters are plain Objective-C calls on a fresh object.
    let config = unsafe {
        let config = SCStreamConfiguration::new();
        config.setSourceRect(rect(px / scale, py / scale, pw / scale, ph / scale));
        config.setWidth(pw as usize);
        config.setHeight(ph as usize);
        config.setShowsCursor(false);
        config.setCaptureResolution(SCCaptureResolutionType::Best);
        in_srgb(&config);
        config
    };
    capture_with(&filter, &config, scale as f32)
}

/// A window on screen, as the window picker needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub id: u32,
    /// Global points, top-left origin.
    pub bounds: [f64; 4],
}

/// Ordinary app windows on screen, front to back, leaving out this app's own. Needs no
/// permission: only positions are read, not names or contents.
pub fn window_list() -> Vec<WindowInfo> {
    let pid = std::process::id() as i64;
    let mut out = Vec::new();
    each_window_on_screen(|id, layer, owner, alpha, r| {
        // Layer 0 is where ordinary windows live; menus, the Dock and overlays sit above.
        if layer == 0 && owner != pid && alpha > 0.01 && r.size.width >= 40.0 && r.size.height >= 40.0 {
            out.push(WindowInfo { id, bounds: [r.origin.x, r.origin.y, r.size.width, r.size.height] });
        }
    });
    out
}

/// Calls `f` with the id, layer, owning process, alpha and bounds of every window on screen,
/// front to back.
fn each_window_on_screen(mut f: impl FnMut(u32, i64, i64, f64, CGRect)) {
    // SAFETY: the array and its dictionaries are valid until the array is released; every
    // value is null-checked before it is read into a correctly sized local.
    unsafe {
        let list = CGWindowListCopyWindowInfo(WINDOW_LIST_ON_SCREEN, 0);
        if list.is_null() {
            return;
        }
        let int = |dict: *const c_void, key: *const c_void| {
            let value = CFDictionaryGetValue(dict, key);
            let mut n: i64 = 0;
            (!value.is_null() && CFNumberGetValue(value, CF_NUMBER_I64, (&raw mut n).cast())).then_some(n)
        };
        for i in 0..CFArrayGetCount(list) {
            let dict = CFArrayGetValueAtIndex(list, i);
            if dict.is_null() {
                continue;
            }
            let alpha = {
                let value = CFDictionaryGetValue(dict, kCGWindowAlpha);
                let mut a: f64 = 1.0;
                if !value.is_null() {
                    CFNumberGetValue(value, CF_NUMBER_F64, (&raw mut a).cast());
                }
                a
            };
            let bounds = CFDictionaryGetValue(dict, kCGWindowBounds);
            let mut r = rect(0.0, 0.0, 0.0, 0.0);
            if bounds.is_null() || !CGRectMakeWithDictionaryRepresentation(bounds, &raw mut r) {
                continue;
            }
            let (Some(id), Some(layer), Some(owner)) = (int(dict, kCGWindowNumber), int(dict, kCGWindowLayer), int(dict, kCGWindowOwnerPID)) else { continue };
            f(id as u32, layer, owner, alpha, r);
        }
        CFRelease(list);
    }
}

/// Captures one window on a transparent background, with its shadow. Blocks.
pub fn capture_window(id: u32) -> Result<Shot, String> {
    // SAFETY: plain property reads on valid objects.
    let find = |content: &SCShareableContent| unsafe { content.windows() }.iter().find(|w| unsafe { w.windowID() } == id);
    // A window opened since the last listing isn't in it: list again before giving up.
    let window = match listing().and_then(|content| find(&content)) {
        Some(window) => window,
        None => find(&*relist()?).ok_or("that window is no longer on screen")?,
    };
    // SAFETY: designated initializer with a valid window.
    let filter = unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window) };
    // SAFETY: plain property reads.
    let (scale, size) = unsafe { (filter.pointPixelScale() as f64, filter.contentRect().size) };
    let scale = if scale > 0.0 { scale } else { 1.0 };
    // SAFETY: `new` and the setters are plain Objective-C calls on a fresh object.
    let config = unsafe {
        let config = SCStreamConfiguration::new();
        config.setWidth((size.width * scale).round().max(1.0) as usize);
        config.setHeight((size.height * scale).round().max(1.0) as usize);
        config.setShowsCursor(false);
        config.setCaptureResolution(SCCaptureResolutionType::Best);
        in_srgb(&config);
        config
    };
    capture_with(&filter, &config, scale as f32)
}

/// Asks for the screenshot in sRGB, the space a `Shot` is in, so the window server converts
/// from the display's colour space as it composes the image. Left in the display's space, every
/// pixel would be colour-matched again on the CPU when the image is drawn into the shot.
fn in_srgb(config: &SCStreamConfiguration) {
    // SAFETY: `kCGColorSpaceSRGB` is a static `CFStringRef` constant.
    unsafe { config.setColorSpaceName(&*kCGColorSpaceSRGB.cast::<CFString>()) };
}

/// Decodes any image format macOS reads (PNG, JPEG, HEIC, TIFF, WebP…) from `bytes`.
pub fn decode_image(bytes: &[u8]) -> Result<Shot, String> {
    // SAFETY: each Create result is null-checked and released; the image is drawn, not kept.
    unsafe {
        // The bytes are only read while this call runs, so the data wraps them uncopied.
        let data = CFDataCreateWithBytesNoCopy(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, kCFAllocatorNull);
        if data.is_null() {
            return Err("out of memory".into());
        }
        let source = CGImageSourceCreateWithData(data, std::ptr::null());
        CFRelease(data);
        if source.is_null() {
            return Err("not an image macOS can read".into());
        }
        let image = CGImageSourceCreateImageAtIndex(source, 0, std::ptr::null());
        CFRelease(source);
        if image.is_null() {
            return Err("not an image macOS can read".into());
        }
        let shot = rgba_from_image(image, 1.0);
        CFRelease(image);
        shot
    }
}

/// The quality lossy formats are written at: visually lossless for screenshots.
const LOSSY_QUALITY: f64 = 0.9;

/// Encodes `shot` as `format` with ImageIO, tagged with its pixel density.
pub fn encode_image(shot: &Shot, format: crate::shot::Format) -> Result<Vec<u8>, String> {
    let (w, h) = (shot.width as usize, shot.height as usize);
    // SAFETY: every Create is null-checked and released. The image reads its pixels from a
    // buffer that outlives it: the shot's own, or `buf`, both alive until this returns, and the
    // destination is finalized (which is when the pixels are read) before then.
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let mut buf = Vec::new();
        let image = if shot.opaque {
            // Nothing to premultiply: the encoder reads the shot's pixels where they are.
            let provider = CGDataProviderCreateWithData(std::ptr::null_mut(), shot.rgba.as_ptr().cast(), shot.rgba.len(), std::ptr::null());
            let image = CGImageCreate(w, h, 8, 32, w * 4, space, ALPHA_NONE_SKIP_LAST, provider, std::ptr::null(), false, 0);
            CGDataProviderRelease(provider);
            image
        } else {
            // Premultiplied for the bitmap context; JPEG has no alpha, so it gets a white backing.
            let opaque = format == crate::shot::Format::Jpeg;
            buf = shot.rgba.to_vec();
            for px in buf.chunks_exact_mut(4) {
                let a = px[3] as u32;
                if a != 255 {
                    for c in &mut px[..3] {
                        *c = if opaque { ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8 } else { ((*c as u32 * a + 127) / 255) as u8 };
                    }
                    if opaque {
                        px[3] = 255;
                    }
                }
            }
            let ctx = CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 8, w * 4, space, ALPHA_PREMULTIPLIED_LAST);
            if ctx.is_null() {
                CGColorSpaceRelease(space);
                return Err("could not allocate a bitmap to encode".into());
            }
            let image = CGBitmapContextCreateImage(ctx);
            CGContextRelease(ctx);
            image
        };
        CGColorSpaceRelease(space);
        if image.is_null() {
            return Err("could not make an image to encode".into());
        }
        let uti = format.uti();
        let uti = CFStringCreateWithBytes(std::ptr::null(), uti.as_ptr(), uti.len() as isize, 0x0800_0100, false);
        let data = CFDataCreateMutable(std::ptr::null(), 0);
        let dest = CGImageDestinationCreateWithData(data, uti, 1, std::ptr::null());
        CFRelease(uti);
        if dest.is_null() {
            CGImageRelease(image);
            CFRelease(data);
            return Err(format!("macOS can't write {} here", format.label()));
        }
        let (quality, dpi) = (LOSSY_QUALITY, 72.0 * shot.scale as f64);
        let number = |v: &f64| CFNumberCreate(std::ptr::null(), CF_NUMBER_F64, (v as *const f64).cast());
        let values = [number(&quality), number(&dpi), number(&dpi)];
        let keys = [kCGImageDestinationLossyCompressionQuality, kCGImagePropertyDPIWidth, kCGImagePropertyDPIHeight];
        let props = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            3,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        );
        for v in values {
            CFRelease(v);
        }
        CGImageDestinationAddImage(dest, image, props);
        let ok = CGImageDestinationFinalize(dest);
        CFRelease(props);
        CFRelease(dest);
        CGImageRelease(image);
        let out = if ok { Ok(std::slice::from_raw_parts(CFDataGetBytePtr(data), CFDataGetLength(data) as usize).to_vec()) } else { Err(format!("couldn't encode {}", format.label())) };
        CFRelease(data);
        drop(buf);
        out
    }
}

fn capture_with(filter: &SCContentFilter, config: &SCStreamConfiguration, scale: f32) -> Result<Shot, String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |image: *mut CGImage, err: *mut NSError| {
        crate::trace::mark("  screenshot arrived");
        let res = if image.is_null() {
            Err(error_text(err))
        } else {
            // SAFETY: a non-null image is valid for the handler's duration; it is read, not kept.
            unsafe { rgba_from_capture(image.cast(), scale) }
        };
        let _ = tx.send(res);
    });
    // SAFETY: the block matches the selector's signature and is copied by the callee.
    unsafe { SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(filter, config, Some(&block)) };
    rx.recv_timeout(CAPTURE_TIMEOUT).map_err(|_| "timed out waiting for the screenshot".to_string())?
}

/// `kCGBitmapByteOrderMask` and `kCGBitmapByteOrder32Little`; with alpha first, that is BGRA in
/// memory. `kCGImageAlphaPremultipliedFirst` is the alpha a window capture has.
const BYTE_ORDER_MASK: u32 = 0x7000;
const BYTE_ORDER_32_LITTLE: u32 = 0x2000;
const ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
const ALPHA_NONE_SKIP_FIRST: u32 = 6;

/// A screenshot's pixels as a shot, read straight out of the image when it is what
/// ScreenCaptureKit was asked for (8-bit BGRA in sRGB), which it always has been.
///
/// Drawing the image into a bitmap would do too, and is what happens for anything else, but
/// CoreGraphics keeps a decoded copy of every image it draws in a cache of its own: 9 MB for
/// each 1920 × 1200 capture, 59 MB for a 5K one, held long after the capture is done. Reading
/// the bytes makes no such copy, and is quicker.
///
/// # Safety
/// `image` must be a valid `CGImageRef`.
unsafe fn rgba_from_capture(image: *const c_void, scale: f32) -> Result<Shot, String> {
    // SAFETY: the caller guarantees a valid image; its provider and colour space belong to it;
    // the copied name and data are null-checked and released; rows are read inside the data,
    // whose length is checked against the image's size first.
    unsafe {
        let (w, h, stride) = (CGImageGetWidth(image), CGImageGetHeight(image), CGImageGetBytesPerRow(image));
        let alpha = CGImageGetAlphaInfo(image);
        let name = CGColorSpaceCopyName(CGImageGetColorSpace(image));
        let srgb = !name.is_null() && CFEqual(name, kCGColorSpaceSRGB);
        if !name.is_null() {
            CFRelease(name);
        }
        let bgra = CGImageGetBitsPerComponent(image) == 8
            && CGImageGetBitsPerPixel(image) == 32
            && CGImageGetBitmapInfo(image) & BYTE_ORDER_MASK == BYTE_ORDER_32_LITTLE
            && [ALPHA_PREMULTIPLIED_FIRST, ALPHA_NONE_SKIP_FIRST].contains(&alpha);
        if !(srgb && bgra) || w == 0 || h == 0 || stride < w * 4 {
            return rgba_from_image(image, scale);
        }
        let data = CGDataProviderCopyData(CGImageGetDataProvider(image));
        if data.is_null() {
            return rgba_from_image(image, scale);
        }
        if (CFDataGetLength(data) as usize) < stride * (h - 1) + w * 4 {
            CFRelease(data);
            return rgba_from_image(image, scale);
        }
        let opaque = alpha == ALPHA_NONE_SKIP_FIRST;
        let base = CFDataGetBytePtr(data);
        let mut buf = Shot::buffer(w * h * 4);
        let pixels = Shot::pixels_mut(&mut buf);
        for (row, out) in pixels.chunks_exact_mut(w * 4).enumerate() {
            let line = std::slice::from_raw_parts(base.add(row * stride), w * 4);
            for (o, i) in out.chunks_exact_mut(4).zip(line.chunks_exact(4)) {
                o.copy_from_slice(&[i[2], i[1], i[0], if opaque { 255 } else { i[3] }]);
            }
        }
        CFRelease(data);
        if !opaque {
            unpremultiply(pixels);
        }
        crate::trace::mark("  screenshot in sRGB pixels");
        Ok(Shot::from_shared(w as u32, h as u32, buf, scale, opaque))
    }
}

/// Draws `image` into an sRGB RGBA8 buffer, the one the shot keeps, and un-premultiplies it
/// unless the image says it has no transparency (a display capture has none).
///
/// # Safety
/// `image` must be a valid `CGImageRef`.
unsafe fn rgba_from_image(image: *const c_void, scale: f32) -> Result<Shot, String> {
    // SAFETY: the caller guarantees a valid image; the context draws into `buf`, which outlives it.
    unsafe {
        let (w, h) = (CGImageGetWidth(image), CGImageGetHeight(image));
        if w == 0 || h == 0 {
            return Err("the screenshot was empty".into());
        }
        let opaque = ALPHA_NONE.contains(&CGImageGetAlphaInfo(image));
        let mut buf = Shot::buffer(w * h * 4);
        let pixels = Shot::pixels_mut(&mut buf);
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(pixels.as_mut_ptr().cast(), w, h, 8, w * 4, space, ALPHA_PREMULTIPLIED_LAST);
        CGColorSpaceRelease(space);
        if ctx.is_null() {
            return Err("could not allocate a bitmap for the screenshot".into());
        }
        // The buffer is clear, so replacing it gives what compositing over it would, without
        // reading it back.
        CGContextSetBlendMode(ctx, BLEND_COPY);
        CGContextDrawImage(ctx, rect(0.0, 0.0, w as f64, h as f64), image);
        CGContextRelease(ctx);
        if !opaque {
            unpremultiply(pixels);
        }
        crate::trace::mark("  screenshot in sRGB pixels");
        Ok(Shot::from_shared(w as u32, h as u32, buf, scale, opaque))
    }
}

/// Premultiplied RGBA to straight RGBA, in place. Opaque and clear pixels are left alone.
pub fn unpremultiply(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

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

/// AppKit's dynamic system colours, resolved for one appearance, as straight sRGB `[r, g, b, a]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemColors {
    pub window_background: [f32; 4],
    pub under_page_background: [f32; 4],
    pub control_background: [f32; 4],
    pub label: [f32; 4],
    pub secondary_label: [f32; 4],
    pub tertiary_label: [f32; 4],
    pub separator: [f32; 4],
    pub fill: [f32; 4],
    pub secondary_fill: [f32; 4],
    pub tertiary_fill: [f32; 4],
    pub quaternary_fill: [f32; 4],
    pub red: [f32; 4],
}

fn srgb(color: &NSColor) -> [f32; 4] {
    color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()).map_or([0.0, 0.0, 0.0, 1.0], |c| {
        [c.redComponent() as f32, c.greenComponent() as f32, c.blueComponent() as f32, c.alphaComponent() as f32]
    })
}

/// Reads the system colours as they are in the light or dark appearance. HIG › Color: "Avoid
/// hard-coding system color values"; these follow the release, the accessibility settings and
/// Increase Contrast. Cheap enough, but callers should cache the result.
/// The system colours as `dark` (or light) resolves them, and with `high_contrast` the
/// Increase Contrast variants (HIG › Accessibility: the accessibility appearances).
pub fn system_colors(dark: bool, high_contrast: bool) -> SystemColors {
    // SAFETY: the appearance names are valid static strings.
    let name = unsafe {
        match (dark, high_contrast) {
            (false, false) => NSAppearanceNameAqua,
            (true, false) => NSAppearanceNameDarkAqua,
            (false, true) => NSAppearanceNameAccessibilityHighContrastAqua,
            (true, true) => NSAppearanceNameAccessibilityHighContrastDarkAqua,
        }
    };
    let read = || SystemColors {
        window_background: srgb(&NSColor::windowBackgroundColor()),
        under_page_background: srgb(&NSColor::underPageBackgroundColor()),
        control_background: srgb(&NSColor::controlBackgroundColor()),
        label: srgb(&NSColor::labelColor()),
        secondary_label: srgb(&NSColor::secondaryLabelColor()),
        tertiary_label: srgb(&NSColor::tertiaryLabelColor()),
        separator: srgb(&NSColor::separatorColor()),
        fill: srgb(&NSColor::systemFillColor()),
        secondary_fill: srgb(&NSColor::secondarySystemFillColor()),
        tertiary_fill: srgb(&NSColor::tertiarySystemFillColor()),
        quaternary_fill: srgb(&NSColor::quaternarySystemFillColor()),
        red: srgb(&NSColor::systemRedColor()),
    };
    let Some(appearance) = NSAppearance::appearanceNamed(name) else { return read() };
    let out = std::cell::Cell::new(None);
    let block = block2::StackBlock::new(|| out.set(Some(read())));
    appearance.performAsCurrentDrawingAppearance(&block);
    out.take().unwrap_or_else(read)
}

/// Whether menus put a symbol beside their items: macOS 26 and later (HIG › Menus). Earlier
/// releases show text only, and an app's own menu shouldn't be the odd one out.
pub fn menus_show_symbols() -> bool {
    let at_least = objc2_foundation::NSOperatingSystemVersion { majorVersion: 26, minorVersion: 0, patchVersion: 0 };
    objc2_foundation::NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(at_least)
}

/// Gives the menu bar item's menu SF Symbols, as AppKit gives the standard menu items theirs on
/// macOS 26 and later. Rune builds that menu as a real `NSMenu` but has no item images, so this
/// watches `NSMenuDidAddItemNotification` (posted synchronously as each item is added, before
/// the menu is shown) and sets the symbol `symbol_for` names for the item's title. Only items
/// whose action is Rune's tray menu action are touched, so other menus are left alone. Does
/// nothing before macOS 26. Call once, on the main thread.
pub fn decorate_tray_menus(symbol_for: fn(&str) -> Option<&'static str>) {
    use objc2::sel;
    use objc2_app_kit::{NSImage, NSMenu, NSMenuDidAddItemNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSString};
    use std::ptr::NonNull;

    static ONCE: std::sync::Once = std::sync::Once::new();
    if !menus_show_symbols() {
        return;
    }
    ONCE.call_once(|| {
        let block = RcBlock::new(move |note: NonNull<NSNotification>| {
            if objc2::MainThreadMarker::new().is_none() {
                return;
            }
            // SAFETY: AppKit passes a live notification for the duration of the call.
            let note = unsafe { note.as_ref() };
            let Some(menu) = note.object().and_then(|o| o.downcast::<NSMenu>().ok()) else { return };
            for i in 0..menu.numberOfItems() {
                let Some(item) = menu.itemAtIndex(i) else { continue };
                if item.action() != Some(sel!(runeTrayMenuPick:)) || item.image().is_some() {
                    continue;
                }
                let Some(name) = symbol_for(&item.title().to_string()) else { continue };
                // The title names the item, so the symbol needs no description of its own.
                if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None) {
                    item.setImage(Some(&image));
                }
            }
        });
        // SAFETY: a valid notification name, any sender, delivered synchronously on the
        // posting thread; the observer lives for the rest of the process.
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSMenuDidAddItemNotification),
                None,
                None,
                &block,
            )
        };
        std::mem::forget(observer);
    });
}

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

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

pub fn desktop_dir() -> PathBuf {
    home_dir().join("Desktop")
}

/// `~/Library/Application Support/Glimp`
pub fn support_dir() -> PathBuf {
    home_dir().join("Library/Application Support/Glimp")
}

/// `~/Library/Caches/Glimp`, for captures the user hasn't saved yet.
pub fn cache_dir() -> PathBuf {
    home_dir().join("Library/Caches/Glimp")
}

/// Shows `path` selected in Finder.
pub fn reveal_in_finder(path: &Path) {
    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiply_restores_straight_colour() {
        // 50% alpha, premultiplied white is (128, 128, 128, 128).
        let mut px = [128, 128, 128, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        unpremultiply(&mut px);
        assert_eq!(&px[..4], &[255, 255, 255, 128]);
        assert_eq!(&px[4..8], &[10, 20, 30, 255], "opaque pixels are untouched");
        assert_eq!(&px[8..], &[0, 0, 0, 0], "clear pixels are untouched");
    }

    #[test]
    fn decode_reads_back_an_encoded_png() {
        let mut px = Vec::new();
        for y in 0..4u8 {
            for x in 0..6u8 {
                px.extend_from_slice(&[x * 40, y * 60, 200, 255]);
            }
        }
        let shot = Shot::new(6, 4, px, 1.0);
        let back = decode_image(&shot.png().unwrap()).unwrap();
        assert_eq!((back.width, back.height), (6, 4));
        let off = shot.rgba.iter().zip(back.rgba.iter()).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
        assert!(off <= 2, "sRGB in, sRGB out: the worst channel is off by {off}");
    }

    #[test]
    fn decode_rejects_junk() {
        assert!(decode_image(b"definitely not an image").is_err());
    }

    #[test]
    fn the_window_list_is_readable_without_permission() {
        // Only shape is asserted: what's on screen varies. Every entry is a real rectangle.
        for w in window_list() {
            assert!(w.bounds[2] >= 40.0 && w.bounds[3] >= 40.0, "{w:?}");
        }
    }

    #[test]
    fn system_colours_resolve_per_appearance() {
        let (light, dark) = (system_colors(false, false), system_colors(true, false));
        let luma = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!(luma(light.window_background) > 0.7, "light windows are light: {:?}", light.window_background);
        assert!(luma(dark.window_background) < 0.3, "dark windows are dark: {:?}", dark.window_background);
        assert!(luma(light.label) < 0.2 && luma(dark.label) > 0.8, "labels contrast with them");
        assert!(light.secondary_label[3] < light.label[3], "secondary labels are quieter");
        assert!(light.red[0] > 0.8 && light.red[1] < 0.4, "system red is red: {:?}", light.red);
        if std::env::var_os("GLIMP_PRINT_COLORS").is_some() {
            println!("light {light:#?}\ndark {dark:#?}");
        }
    }

    #[test]
    fn timestamp_has_the_macos_shape() {
        let t = timestamp();
        assert_eq!(t.len(), "2026-12-14 at 15.42.10".len(), "{t}");
        assert!(t.contains(" at "));
    }
}
