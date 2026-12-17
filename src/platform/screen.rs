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
    SCCaptureResolutionType, SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent,
    SCStreamConfiguration, SCWindow,
};

use super::ffi::*;
use super::image::rgba_from_capture;
use super::{SendPtr, pooled};
use crate::capture::shot::Shot;

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(8);

const WINDOW_LIST_ON_SCREEN: u32 = 1 | 16;

fn error_text(err: *mut NSError) -> String {
    if err.is_null() {
        return "no image was returned".into();
    }
    unsafe { (*err).localizedDescription().to_string() }
}

pub(super) fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        let res = unsafe { Retained::retain(content) }.ok_or_else(|| error_text(err));
        let _ = tx.send(res.map(SendPtr));
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false, false, &block,
        )
    };
    rx.recv_timeout(CAPTURE_TIMEOUT)
        .map_err(|_| "timed out asking macOS what can be captured".to_string())?
        .map(|p| p.0)
}

static LISTING: Mutex<Option<SendPtr<Retained<SCShareableContent>>>> = Mutex::new(None);

fn listing() -> Option<Retained<SCShareableContent>> {
    LISTING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|l| l.0.clone())
}

pub fn refresh_listing() -> Result<(), String> {
    pooled(|| relist().map(|_| ()))
}

fn relist() -> Result<Retained<SCShareableContent>, String> {
    let content = shareable_content()?;
    crate::diag::trace::mark("  listed what can be captured");
    *LISTING.lock().unwrap_or_else(|e| e.into_inner()) = Some(SendPtr(content.clone()));
    Ok(content)
}

#[derive(Default)]
pub(crate) struct Census {
    pub own: Vec<u32>,
    pub menu_bars: Vec<[f64; 4]>,
    pub indicators: Vec<(u32, [f64; 4])>,
}

const MENU_BAR_LAYER: i64 = 24;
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
        } else if layer >= INDICATOR_LAYER
            && r.size.width <= INDICATOR_SIDE
            && r.size.height <= INDICATOR_SIDE
            && r.size.width > 0.0
        {
            census.indicators.push((id, bounds));
        }
    });
    census
}

pub(crate) fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

pub(crate) fn listing_with(own: &[u32]) -> Result<Retained<SCShareableContent>, String> {
    let has_all = |content: &SCShareableContent| {
        let ids: Vec<u32> = unsafe { content.windows() }
            .iter()
            .map(|w| unsafe { w.windowID() })
            .collect();
        own.iter().all(|id| ids.contains(id))
    };
    match listing().filter(|content| has_all(content)) {
        Some(content) => Ok(content),
        None => relist(),
    }
}

pub(crate) fn listing_again() -> Result<Retained<SCShareableContent>, String> {
    relist()
}

pub(crate) fn display_bounds(display: u32) -> [f64; 4] {
    let r = unsafe { CGDisplayBounds(display) };
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

struct Plan {
    display: Retained<SCDisplay>,
    frame: CGRect,
    excluded: Vec<Retained<SCWindow>>,
}

impl Plan {
    fn from(content: &SCShareableContent, area: [f64; 4], census: &Census, lenient: bool) -> Option<Plan> {
        let displays = unsafe { content.displays() };
        let overlap = |d: &SCDisplay| {
            let f = unsafe { d.frame() };
            let w = (area[0] + area[2]).min(f.origin.x + f.size.width) - area[0].max(f.origin.x);
            let h = (area[1] + area[3]).min(f.origin.y + f.size.height) - area[1].max(f.origin.y);
            w.max(0.0) * h.max(0.0)
        };
        let display = displays
            .iter()
            .max_by(|a, b| overlap(a).total_cmp(&overlap(b)))
            .filter(|d| overlap(d) > 0.0)?;
        let frame = unsafe { display.frame() };
        if display_bounds(unsafe { display.displayID() })
            != [frame.origin.x, frame.origin.y, frame.size.width, frame.size.height]
        {
            return None;
        }
        let indicators: Vec<u32> = census
            .indicators
            .iter()
            .filter(|(_, at)| overlaps(*at, area))
            .map(|(id, _)| *id)
            .collect();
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
        let excluded = [excluded, super::desktop::icons_to_leave_out(content)].concat();
        (own == census.own.len() && (lenient || dots == indicators.len())).then_some(Plan {
            display,
            frame,
            excluded,
        })
    }
}

pub fn bench_content_query() -> bool {
    shareable_content().is_ok()
}

pub fn bench_forget_listing() {
    *LISTING.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn main_display_bounds() -> [f64; 4] {
    let r = unsafe { CGDisplayBounds(CGMainDisplayID()) };
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

pub fn capture_rect(area: [f64; 4]) -> Result<Shot, String> {
    let census = census();
    let plan = match listing().and_then(|content| Plan::from(&content, area, &census, false)) {
        Some(plan) => plan,
        None => Plan::from(&*relist()?, area, &census, true).ok_or("the selection is not on any display")?,
    };
    let (display, frame) = (plan.display, plan.frame);
    let excluded = NSArray::from_retained_slice(&plan.excluded);
    let filter =
        unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &excluded) };
    let scale = unsafe { filter.pointPixelScale() } as f64;
    let scale = if scale > 0.0 { scale } else { 1.0 };

    let x0 = (area[0].max(frame.origin.x) - frame.origin.x) * scale;
    let y0 = (area[1].max(frame.origin.y) - frame.origin.y) * scale;
    let x1 = ((area[0] + area[2]).min(frame.origin.x + frame.size.width) - frame.origin.x) * scale;
    let y1 = ((area[1] + area[3]).min(frame.origin.y + frame.size.height) - frame.origin.y) * scale;
    let (px, py) = (x0.round(), y0.round());
    let (pw, ph) = ((x1.round() - px).max(1.0), (y1.round() - py).max(1.0));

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

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub id: u32,
    pub bounds: [f64; 4],
}

pub fn window_list() -> Vec<WindowInfo> {
    let pid = std::process::id() as i64;
    let mut out = Vec::new();
    each_window_on_screen(|id, layer, owner, alpha, r| {
        if layer == 0 && owner != pid && alpha > 0.01 && r.size.width >= 40.0 && r.size.height >= 40.0 {
            out.push(WindowInfo {
                id,
                bounds: [r.origin.x, r.origin.y, r.size.width, r.size.height],
            });
        }
    });
    out
}

fn each_window_on_screen(mut f: impl FnMut(u32, i64, i64, f64, CGRect)) {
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
            let (Some(id), Some(layer), Some(owner)) = (
                int(dict, kCGWindowNumber),
                int(dict, kCGWindowLayer),
                int(dict, kCGWindowOwnerPID),
            ) else {
                continue;
            };
            f(id as u32, layer, owner, alpha, r);
        }
        CFRelease(list);
    }
}

pub fn capture_window(id: u32, shadow: bool) -> Result<Shot, String> {
    let find = |content: &SCShareableContent| {
        unsafe { content.windows() }
            .iter()
            .find(|w| unsafe { w.windowID() } == id)
    };
    let window = match listing().and_then(|content| find(&content)) {
        Some(window) => window,
        None => find(&*relist()?).ok_or("that window is no longer on screen")?,
    };
    let filter = unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window) };
    let (scale, size) = unsafe { (filter.pointPixelScale() as f64, filter.contentRect().size) };
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let config = unsafe {
        let config = SCStreamConfiguration::new();
        config.setWidth((size.width * scale).round().max(1.0) as usize);
        config.setHeight((size.height * scale).round().max(1.0) as usize);
        config.setShowsCursor(false);
        config.setIgnoreShadowsSingleWindow(!shadow);
        config.setShouldBeOpaque(false);
        config.setCaptureResolution(SCCaptureResolutionType::Best);
        in_srgb(&config);
        config
    };
    capture_with(&filter, &config, scale as f32)
}

fn in_srgb(config: &SCStreamConfiguration) {
    unsafe { config.setColorSpaceName(&*kCGColorSpaceSRGB.cast::<CFString>()) };
}

fn capture_with(filter: &SCContentFilter, config: &SCStreamConfiguration, scale: f32) -> Result<Shot, String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |image: *mut CGImage, err: *mut NSError| {
        crate::diag::trace::mark("  screenshot arrived");
        let res = if image.is_null() {
            Err(error_text(err))
        } else {
            unsafe { rgba_from_capture(image.cast(), scale) }
        };
        let _ = tx.send(res);
    });
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(filter, config, Some(&block))
    };
    rx.recv_timeout(CAPTURE_TIMEOUT)
        .map_err(|_| "timed out waiting for the screenshot".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_list_is_readable_without_permission() {
        for w in window_list() {
            assert!(w.bounds[2] >= 40.0 && w.bounds[3] >= 40.0, "{w:?}");
        }
    }
}
