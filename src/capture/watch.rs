//! A live look at the displays while an area is being picked, so that the capture is already in
//! hand when the drag is released.
//!
//! A one-off screenshot from ScreenCaptureKit takes 30 ms when another was taken a moment
//! before and 75 ms otherwise: the system starts a capture session for it, waits for a frame
//! and ends the session, every time. A pick lasts long enough to start one session up front.
//! While the pickers are up, one stream per display keeps its newest frame, and letting go of
//! the selection copies the selected pixels out of that frame, which takes a millisecond or two.
//!
//! Frames arrive only when the screen changes, so the newest one is the screen as it is; the
//! pickers and Glimp's other overlays are left out of them, as they are of any capture. Nothing
//! here is required: when there is no frame to use (the stream is still starting, it stopped,
//! a display or an overlay appeared since), `grab` returns `None` and the caller takes a
//! one-off screenshot as before.
//!
//! One thing a stream changes on screen: while it runs, macOS shows its screen-recording
//! indicator in the menu bar, drawn into the bar itself, so nothing can leave it out of a
//! frame. A screenshot must not show it. So a selection that reaches a menu bar ends the watch
//! at once (`selection`), and its capture is the one-off screenshot, taken once the indicator
//! has had time to go (`settle`). Selections that stay clear of the menu bars, which is nearly
//! all of them, never see it.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_foundation::CFString;
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCCaptureResolutionType, SCContentFilter, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamFrameInfoStatus, SCStreamOutput,
    SCStreamOutputType, SCWindow,
};

use crate::platform::{self, SendPtr};
use crate::capture::shot::Shot;

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMSampleBufferGetImageBuffer(sample: *const c_void) -> *const c_void;
    fn CMSampleBufferGetSampleAttachmentsArray(sample: *const c_void, create: bool) -> *const c_void;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    fn CVPixelBufferLockBaseAddress(buffer: *const c_void, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buffer: *const c_void, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(buffer: *const c_void) -> *const u8;
    fn CVPixelBufferGetBytesPerRow(buffer: *const c_void) -> usize;
    fn CVPixelBufferGetWidth(buffer: *const c_void) -> usize;
    fn CVPixelBufferGetHeight(buffer: *const c_void) -> usize;
    fn CVPixelBufferGetPixelFormatType(buffer: *const c_void) -> u32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFRelease(cf: *const c_void);
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, kind: isize, out: *mut c_void) -> bool;
    static kCGColorSpaceSRGB: *const c_void;
}

/// `kCVPixelBufferLock_ReadOnly`.
const LOCK_READ_ONLY: u64 = 1;
/// `kCFNumberSInt64Type`.
const CF_NUMBER_I64: isize = 4;
/// `kCVPixelFormatType_32BGRA`.
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
/// `SCFrameStatusComplete` and `SCFrameStatusStarted`: the frames that carry the screen. Idle
/// frames (nothing changed) and blank or suspended ones carry no pixels to keep.
const STATUS_WITH_PIXELS: [i64; 2] = [0, 4];
/// How many frames the system may have in flight. One is always kept here, so it needs spares.
const QUEUE_DEPTH: isize = 3;

/// One frame's pixel buffer (a `CVPixelBufferRef`), retained for as long as this lives, which
/// keeps the system from reusing its surface for a later frame.
struct Frame(*const c_void);

// SAFETY: a `CVPixelBuffer` may be retained, read and released from any thread.
unsafe impl Send for Frame {}

impl Frame {
    fn retain(buffer: *const c_void) -> Frame {
        // SAFETY: the caller passes a live pixel buffer.
        Frame(unsafe { CFRetain(buffer) })
    }
}

impl Clone for Frame {
    fn clone(&self) -> Frame {
        Frame::retain(self.0)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: balances the retain this was made with.
        unsafe { CFRelease(self.0) };
    }
}

/// What a stream's output and the code that reads it share.
#[derive(Default)]
struct Latest {
    frame: Mutex<Option<Frame>>,
    /// How many frames have been kept: a scrolling capture reads each one once.
    count: AtomicU64,
    /// The stream ended by itself or never started: its last frame may no longer be the screen.
    stopped: AtomicBool,
}

impl Latest {
    fn frame(&self) -> Option<Frame> {
        if self.stopped.load(Ordering::Relaxed) {
            return None;
        }
        self.frame.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and this class has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "GlimpFrameSink"]
    #[ivars = Arc<Latest>]
    struct Sink;

    unsafe impl NSObjectProtocol for Sink {}

    unsafe impl SCStreamOutput for Sink {
        /// Called on ScreenCaptureKit's queue for every frame: keep it if it carries the screen.
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind != SCStreamOutputType::Screen {
                return;
            }
            let sample: *const c_void = (sample as *const CMSampleBuffer).cast();
            // SAFETY: the sample buffer is valid for this call; everything read from it is
            // null-checked, and the pixel buffer is retained before the call returns.
            unsafe {
                if !STATUS_WITH_PIXELS.contains(&status(sample)) {
                    return;
                }
                let buffer = CMSampleBufferGetImageBuffer(sample);
                if buffer.is_null() || CVPixelBufferGetPixelFormatType(buffer) != BGRA {
                    return;
                }
                let first = {
                    let mut frame = self.ivars().frame.lock().unwrap_or_else(|e| e.into_inner());
                    let first = frame.replace(Frame::retain(buffer)).is_none();
                    self.ivars().count.fetch_add(1, Ordering::Relaxed);
                    first
                };
                if first {
                    crate::diag::trace::mark("  live frame arriving");
                }
            }
        }
    }

    unsafe impl SCStreamDelegate for Sink {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &SCStream, _error: &NSError) {
            self.ivars().stopped.store(true, Ordering::Relaxed);
        }
    }
);

impl Sink {
    fn new(latest: Arc<Latest>) -> Retained<Sink> {
        let this = Sink::alloc().set_ivars(latest);
        // SAFETY: `init` on `NSObject`, straight after the ivars are set.
        unsafe { msg_send![super(this), init] }
    }
}

/// A frame's `SCFrameStatus`, or -1 when it has none.
///
/// # Safety
/// `sample` must be a valid `CMSampleBufferRef`.
unsafe fn status(sample: *const c_void) -> i64 {
    // SAFETY: the attachments array and its dictionary belong to the sample buffer and are
    // valid while it is; each is null-checked.
    unsafe {
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, false);
        if attachments.is_null() || CFArrayGetCount(attachments) < 1 {
            return -1;
        }
        let info = CFArrayGetValueAtIndex(attachments, 0);
        let key: *const c_void = (SCStreamFrameInfoStatus as *const objc2_screen_capture_kit::SCStreamFrameInfo).cast();
        let value = if info.is_null() { std::ptr::null() } else { CFDictionaryGetValue(info, key) };
        let mut status: i64 = -1;
        if value.is_null() || !CFNumberGetValue(value, CF_NUMBER_I64, (&raw mut status).cast()) {
            return -1;
        }
        status
    }
}

/// One display being watched.
struct Eye {
    display: u32,
    /// The display's rectangle in global points when the stream was made.
    frame: [f64; 4],
    /// This app's overlays the stream leaves out, by window id.
    excluded: Vec<u32>,
    latest: Arc<Latest>,
    stream: SendPtr<Retained<SCStream>>,
    /// The stream doesn't retain its output, so this does.
    _sink: SendPtr<Retained<Sink>>,
}

struct Watch {
    session: u64,
    /// Empty once a selection has reached a menu bar.
    eyes: Vec<Eye>,
    /// The menu bars on screen when the watch began, in global points.
    menu_bars: Vec<[f64; 4]>,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
/// When a stream was last stopped: its indicator stays in the menu bar a little longer.
static STOPPED: Mutex<Option<Instant>> = Mutex::new(None);
/// How long the menu bar's recording indicator takes to go after a stream stops: it was still
/// fading at 100 ms and gone by 400 ms, measured on macOS 27.
const INDICATOR_CLEARS: Duration = Duration::from_millis(450);

fn watch() -> std::sync::MutexGuard<'static, Option<Watch>> {
    WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts watching every display for pick `session`. Blocks for as long as it takes to ask
/// what can be captured when the kept answer is out of date, so call it from a worker. The
/// streams start in the background; frames follow in 50 to 150 ms.
pub fn begin(session: u64) {
    let pid = std::process::id() as i32;
    let census = platform::screen::census();
    let on_screen = census.own;
    let Ok(mut content) = platform::screen::listing_with(&on_screen) else { return };
    // Every overlay of this app's that exists, on screen or not: the pickers are told to show
    // as this runs and may not be up yet, and they must never be in a frame. One on screen now
    // is known by its id; the listing's own idea of a window's layer can be from before the
    // window was raised to it.
    // SAFETY: plain property reads on valid objects, here and below.
    let overlays = |content: &objc2_screen_capture_kit::SCShareableContent| -> Vec<Retained<SCWindow>> {
        unsafe { content.windows() }
            .iter()
            .filter(|w| {
                on_screen.contains(&unsafe { w.windowID() })
                    || (unsafe { w.windowLayer() } > 0 && unsafe { w.owningApplication() }.is_some_and(|app| unsafe { app.processID() } == pid))
            })
            .collect()
    };
    let mut own = overlays(&content);
    // None at all means the listing is from before the pickers were made (it is first asked
    // for as the app starts): ask again.
    if own.is_empty() {
        let Ok(fresh) = platform::screen::listing_again() else { return };
        content = fresh;
        own = overlays(&content);
    }
    let excluded_ids: Vec<u32> = own.iter().map(|w| unsafe { w.windowID() }).collect();
    let excluded = NSArray::from_retained_slice(&own);
    let mut eyes = Vec::new();
    for display in unsafe { content.displays() }.iter() {
        let frame = unsafe { display.frame() };
        // SAFETY: designated initializer with valid arguments.
        let filter = unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &excluded) };
        let scale = unsafe { filter.pointPixelScale() } as f64;
        let scale = if scale > 0.0 { scale } else { 1.0 };
        // SAFETY: `new` and the setters are plain Objective-C calls on a fresh object;
        // `kCGColorSpaceSRGB` is a static `CFStringRef` constant.
        let config = unsafe {
            let config = SCStreamConfiguration::new();
            config.setWidth((frame.size.width * scale).round().max(1.0) as usize);
            config.setHeight((frame.size.height * scale).round().max(1.0) as usize);
            config.setShowsCursor(false);
            config.setCaptureResolution(SCCaptureResolutionType::Best);
            config.setColorSpaceName(&*kCGColorSpaceSRGB.cast::<CFString>());
            config.setPixelFormat(BGRA);
            config.setQueueDepth(QUEUE_DEPTH);
            config
        };
        let latest = Arc::new(Latest::default());
        let sink = Sink::new(latest.clone());
        // SAFETY: designated initializer; the delegate and the output are the sink, which the
        // `Eye` keeps alive for as long as the stream.
        let stream = unsafe {
            SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &config, Some(ProtocolObject::from_ref(&*sink)))
        };
        // SAFETY: the output conforms to `SCStreamOutput`; a nil queue is ScreenCaptureKit's own.
        if unsafe { stream.addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*sink), SCStreamOutputType::Screen, None) }.is_err() {
            continue;
        }
        let started = latest.clone();
        let block = RcBlock::new(move |err: *mut NSError| {
            if !err.is_null() {
                started.stopped.store(true, Ordering::Relaxed);
            }
        });
        // SAFETY: the block matches the selector's signature and is copied by the callee.
        unsafe { stream.startCaptureWithCompletionHandler(Some(&block)) };
        eyes.push(Eye {
            display: unsafe { display.displayID() },
            frame: [frame.origin.x, frame.origin.y, frame.size.width, frame.size.height],
            excluded: excluded_ids.clone(),
            latest,
            stream: SendPtr(stream),
            _sink: SendPtr(sink),
        });
    }
    crate::diag::trace::mark_with(|| format!("  watching {} display(s), leaving out {} overlay(s)", eyes.len(), excluded_ids.len()));
    let previous = watch().replace(Watch { session, eyes, menu_bars: census.menu_bars });
    stop(previous.map(|w| w.eyes));
}

/// Stops watching, if `session` is still the pick being watched.
pub fn end(session: u64) {
    let ended = {
        let mut watch = watch();
        if watch.as_ref().is_some_and(|w| w.session == session) { watch.take() } else { None }
    };
    stop(ended.map(|w| w.eyes));
}

/// Stops watching, whichever pick it was for.
pub fn end_any() {
    let ended = watch().take();
    stop(ended.map(|w| w.eyes));
}

/// The selection is now `area` (global points). If it reaches a menu bar, the watch ends here:
/// the recording indicator it puts in that bar must be gone before the bar is captured, and
/// the sooner the stream stops, the sooner it is. Called as the selection is dragged, so it
/// only compares rectangles until one does.
pub fn selection(area: [f64; 4]) {
    let eyes = {
        let mut watch = watch();
        match watch.as_mut() {
            Some(w) if !w.eyes.is_empty() && w.menu_bars.iter().any(|bar| platform::screen::overlaps(*bar, area)) => std::mem::take(&mut w.eyes),
            _ => return,
        }
    };
    crate::diag::trace::mark("  the selection reached a menu bar: no longer watching");
    stop(Some(eyes));
}

/// Before a one-off screenshot of `area`: if it takes in a menu bar and a stream stopped only
/// just now, waits out what is left of the indicator's fade. Blocks for up to `INDICATOR_CLEARS`,
/// and not at all for a capture clear of the menu bars or one with no pick before it.
pub fn settle(area: [f64; 4]) {
    let stopped = *STOPPED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(left) = stopped.and_then(|at| INDICATOR_CLEARS.checked_sub(at.elapsed())) else { return };
    if platform::screen::census().menu_bars.iter().any(|bar| platform::screen::overlaps(*bar, area)) {
        crate::diag::trace::mark_with(|| format!("  waiting {} ms for the recording indicator to go", left.as_millis()));
        std::thread::sleep(left);
    }
}

fn stop(eyes: Option<Vec<Eye>>) {
    for eye in eyes.into_iter().flatten() {
        let Eye { stream, _sink, latest, .. } = eye;
        latest.stopped.store(true, Ordering::Relaxed);
        *STOPPED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        // The stream and its output live until the system says the stream has ended.
        let keep = (SendPtr(stream.0.clone()), _sink);
        let block = RcBlock::new(move |_: *mut NSError| {
            let _ = &keep;
        });
        // SAFETY: the block matches the selector's signature and is copied by the callee.
        unsafe { stream.0.stopCaptureWithCompletionHandler(Some(&block)) };
    }
}

/// The eye on the display that holds most of `area`.
fn eye_for(watch: &Watch, area: [f64; 4]) -> Option<&Eye> {
    let overlap = |eye: &Eye| {
        let f = eye.frame;
        let w = (area[0] + area[2]).min(f[0] + f[2]) - area[0].max(f[0]);
        let h = (area[1] + area[3]).min(f[1] + f[3]) - area[1].max(f[1]);
        w.max(0.0) * h.max(0.0)
    };
    watch.eyes.iter().max_by(|a, b| overlap(a).total_cmp(&overlap(b))).filter(|eye| overlap(eye) > 0.0)
}

/// The eye on the display that holds most of `area`, with its newest frame, when that frame
/// can stand for the screen as it is now.
fn frame_for(watch: &Watch, area: [f64; 4]) -> Option<(&Eye, Frame)> {
    let eye = eye_for(watch, area)?;
    // The display is where it was, and every overlay now on screen is one the stream leaves out.
    if platform::screen::display_bounds(eye.display) != eye.frame || !platform::screen::census().own.iter().all(|id| eye.excluded.contains(id)) {
        crate::diag::trace::mark("  the live frame can't be used");
        return None;
    }
    Some((eye, eye.latest.frame()?))
}

/// Reads `frame`'s pixels: calls `read` with the base address, the bytes per row and the size
/// in pixels, while the buffer is locked.
fn with_pixels<T>(frame: &Frame, read: impl FnOnce(*const u8, usize, usize, usize) -> Option<T>) -> Option<T> {
    // SAFETY: the frame is a retained pixel buffer; its base address is valid between the lock
    // and the unlock, which is the only time `read` sees it.
    unsafe {
        if CVPixelBufferLockBaseAddress(frame.0, LOCK_READ_ONLY) != 0 {
            return None;
        }
        let base = CVPixelBufferGetBaseAddress(frame.0);
        let (stride, w, h) = (CVPixelBufferGetBytesPerRow(frame.0), CVPixelBufferGetWidth(frame.0), CVPixelBufferGetHeight(frame.0));
        let out = if base.is_null() || w == 0 || h == 0 || stride < w * 4 { None } else { read(base, stride, w, h) };
        CVPixelBufferUnlockBaseAddress(frame.0, LOCK_READ_ONLY);
        out
    }
}

/// `area` (global points) as it is on screen now, out of the newest frame of the display that
/// holds most of it. `None` when no frame can be used: take a screenshot instead.
pub fn grab(area: [f64; 4]) -> Option<Shot> {
    // Never a frame with a menu bar in it (see the module's note); `selection` ends the watch
    // when a drag gets there, and this covers a selection that arrived any other way.
    selection(area);
    let guard = watch();
    let (eye, frame) = frame_for(guard.as_ref()?, area)?;
    cut(eye.frame, &frame, area)
}

/// Whether the displays are being watched.
pub fn active() -> bool {
    watch().as_ref().is_some_and(|w| !w.eyes.is_empty())
}

/// What `fresh` found.
pub enum Fresh {
    /// A frame that hadn't been read yet.
    New(Shot),
    /// The screen hasn't changed since the last one.
    Same,
    /// There is no frame to use: take a screenshot instead.
    Gone,
}

/// `area` out of its display's newest frame, when that is a later frame than the one `seen`
/// counts up to: a scrolling capture reads the screen frame by frame through this. Cheap when
/// nothing changed.
pub fn fresh(area: [f64; 4], seen: &mut u64) -> Fresh {
    let guard = watch();
    let Some(eye) = guard.as_ref().and_then(|w| eye_for(w, area)) else { return Fresh::Gone };
    if eye.latest.stopped.load(Ordering::Relaxed) {
        return Fresh::Gone;
    }
    // Read before the frame, so a frame that lands in between is read again rather than missed.
    let count = eye.latest.count.load(Ordering::Relaxed);
    if count == *seen {
        return Fresh::Same;
    }
    let Some((eye, frame)) = guard.as_ref().and_then(|w| frame_for(w, area)) else { return Fresh::Gone };
    let bounds = eye.frame;
    drop(guard);
    match cut(bounds, &frame, area) {
        Some(shot) => {
            *seen = count;
            Fresh::New(shot)
        }
        None => Fresh::Gone,
    }
}

/// `area` (global points) out of `frame`, a frame of the display at `f`.
fn cut(f: [f64; 4], frame: &Frame, area: [f64; 4]) -> Option<Shot> {
    with_pixels(frame, |base, stride, w, h| {
        let scale = w as f64 / f[2];
        // Clamp to the display, then snap to whole device pixels, as a screenshot does.
        let x0 = ((area[0].max(f[0]) - f[0]) * scale).round();
        let y0 = ((area[1].max(f[1]) - f[1]) * scale).round();
        let x1 = (((area[0] + area[2]).min(f[0] + f[2]) - f[0]) * scale).round();
        let y1 = (((area[1] + area[3]).min(f[1] + f[3]) - f[1]) * scale).round();
        let (px, py) = ((x0 as usize).min(w - 1), (y0 as usize).min(h - 1));
        let (pw, ph) = (((x1 - x0).max(1.0) as usize).min(w - px), ((y1 - y0).max(1.0) as usize).min(h - py));
        let mut buffer = Shot::buffer(pw * ph * 4);
        for (row, out) in Shot::pixels_mut(&mut buffer).chunks_exact_mut(pw * 4).enumerate() {
            // SAFETY: the row lies inside the locked buffer: `py + row < h` and `px + pw <= w`,
            // with `stride >= w * 4` checked by `with_pixels`.
            let line = unsafe { std::slice::from_raw_parts(base.add((py + row) * stride + px * 4), pw * 4) };
            for (o, i) in out.chunks_exact_mut(4).zip(line.chunks_exact(4)) {
                o.copy_from_slice(&[i[2], i[1], i[0], 255]);
            }
        }
        Some(Shot::from_shared(pw as u32, ph as u32, buffer, scale as f32, true))
    })
}

/// The luminance of the display at `display` (global points), as the edge map keeps it, with
/// its size in pixels and its scale: from the stream's first frame, waited for up to `wait`.
pub fn luma(display: [f64; 4], wait: Duration) -> Option<(usize, usize, f32, Vec<u8>)> {
    let deadline = Instant::now() + wait;
    loop {
        {
            let guard = watch();
            if let Some((eye, frame)) = guard.as_ref().and_then(|w| frame_for(w, display)) {
                let points = eye.frame[2];
                drop(guard);
                return with_pixels(&frame, |base, stride, w, h| {
                    let mut luma = Vec::with_capacity(w * h);
                    for row in 0..h {
                        // SAFETY: the row lies inside the locked buffer, as in `grab`.
                        let line = unsafe { std::slice::from_raw_parts(base.add(row * stride), w * 4) };
                        luma.extend(line.chunks_exact(4).map(|px| crate::capture::shot::luma(px[2], px[1], px[0])));
                    }
                    Some((w, h, (w as f64 / points) as f32, luma))
                });
            }
            // No watch, or one that has ended, means there is nothing to wait for.
            guard.as_ref().filter(|w| !w.eyes.is_empty())?;
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}
