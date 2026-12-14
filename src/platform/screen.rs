//! Screen capture with ScreenCaptureKit, and what is on screen: the displays, the windows and
//! the listing of what can be captured.
//!
//! Capture calls block on ScreenCaptureKit's completion handlers, so call them from a worker
//! thread, never from the app thread.

use std::ffi::c_void;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_core_foundation::{CFString, CGRect};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCCaptureResolutionType, SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow,
};

use super::ffi::*;
use super::image::rgba_from_capture;
use super::{SendPtr, pooled};
use crate::capture::shot::Shot;

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(8);

/// `kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements`.
const WINDOW_LIST_ON_SCREEN: u32 = 1 | 16;

fn error_text(err: *mut NSError) -> String {
    if err.is_null() {
        return "no image was returned".into();
    }
    // SAFETY: a non-null `NSError*` handed to a completion handler is valid for its duration.
    unsafe { (*err).localizedDescription().to_string() }
}

/// What ScreenCaptureKit can capture right now: every display and window, on screen or not,
/// so this app's own hidden overlays are in it too. Blocks.
pub(super) fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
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

/// Asks macOS again what can be captured and keeps the answer for the captures that follow.
/// Blocks, so call it from a worker: when the app starts, when a pick begins (the answer is
/// back long before the drag ends) and after each capture.
pub fn refresh_listing() -> Result<(), String> {
    pooled(|| relist().map(|_| ()))
}

fn relist() -> Result<Retained<SCShareableContent>, String> {
    let content = shareable_content()?;
    crate::diag::trace::mark("  listed what can be captured");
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

fn capture_with(filter: &SCContentFilter, config: &SCStreamConfiguration, scale: f32) -> Result<Shot, String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |image: *mut CGImage, err: *mut NSError| {
        crate::diag::trace::mark("  screenshot arrived");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_list_is_readable_without_permission() {
        // Only shape is asserted: what's on screen varies. Every entry is a real rectangle.
        for w in window_list() {
            assert!(w.bounds[2] >= 40.0 && w.bounds[3] >= 40.0, "{w:?}");
        }
    }
}
