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
    SCCaptureResolutionType, SCContentFilter, SCStream, SCStreamConfiguration, SCStreamDelegate,
    SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType, SCWindow,
};

use crate::capture::shot::Shot;
use crate::platform::{self, SendPtr};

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

const LOCK_READ_ONLY: u64 = 1;
const CF_NUMBER_I64: isize = 4;
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
const STATUS_WITH_PIXELS: [i64; 2] = [0, 4];
const QUEUE_DEPTH: isize = 3;

struct Frame(*const c_void);

unsafe impl Send for Frame {}

impl Frame {
    fn retain(buffer: *const c_void) -> Frame {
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
        unsafe { CFRelease(self.0) };
    }
}

#[derive(Default)]
struct Latest {
    frame: Mutex<Option<Frame>>,
    count: AtomicU64,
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
    #[unsafe(super(NSObject))]
    #[name = "GlimpFrameSink"]
    #[ivars = Arc<Latest>]
    struct Sink;

    unsafe impl NSObjectProtocol for Sink {}

    unsafe impl SCStreamOutput for Sink {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind != SCStreamOutputType::Screen {
                return;
            }
            let sample: *const c_void = (sample as *const CMSampleBuffer).cast();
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
        unsafe { msg_send![super(this), init] }
    }
}

unsafe fn status(sample: *const c_void) -> i64 {
    unsafe {
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, false);
        if attachments.is_null() || CFArrayGetCount(attachments) < 1 {
            return -1;
        }
        let info = CFArrayGetValueAtIndex(attachments, 0);
        let key: *const c_void = (SCStreamFrameInfoStatus as *const objc2_screen_capture_kit::SCStreamFrameInfo).cast();
        let value = if info.is_null() {
            std::ptr::null()
        } else {
            CFDictionaryGetValue(info, key)
        };
        let mut status: i64 = -1;
        if value.is_null() || !CFNumberGetValue(value, CF_NUMBER_I64, (&raw mut status).cast()) {
            return -1;
        }
        status
    }
}

struct Eye {
    display: u32,
    frame: [f64; 4],
    excluded: Vec<u32>,
    latest: Arc<Latest>,
    stream: SendPtr<Retained<SCStream>>,
    _sink: SendPtr<Retained<Sink>>,
}

struct Watch {
    session: u64,
    eyes: Vec<Eye>,
    menu_bars: Vec<[f64; 4]>,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
static STOPPED: Mutex<Option<Instant>> = Mutex::new(None);
const INDICATOR_CLEARS: Duration = Duration::from_millis(450);

fn watch() -> std::sync::MutexGuard<'static, Option<Watch>> {
    WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn begin(session: u64) {
    let pid = std::process::id() as i32;
    let census = platform::screen::census();
    let on_screen = census.own;
    let Ok(mut content) = platform::screen::listing_with(&on_screen) else {
        return;
    };
    let overlays = |content: &objc2_screen_capture_kit::SCShareableContent| -> Vec<Retained<SCWindow>> {
        unsafe { content.windows() }
            .iter()
            .filter(|w| {
                on_screen.contains(&unsafe { w.windowID() })
                    || (unsafe { w.windowLayer() } > 0
                        && unsafe { w.owningApplication() }.is_some_and(|app| unsafe { app.processID() } == pid))
            })
            .collect()
    };
    let mut own = overlays(&content);
    if own.is_empty() {
        let Ok(fresh) = platform::screen::listing_again() else {
            return;
        };
        content = fresh;
        own = overlays(&content);
    }
    let excluded_ids: Vec<u32> = own.iter().map(|w| unsafe { w.windowID() }).collect();
    own.extend(platform::desktop::icons_to_leave_out(&content));
    let excluded = NSArray::from_retained_slice(&own);
    let mut eyes = Vec::new();
    for display in unsafe { content.displays() }.iter() {
        let frame = unsafe { display.frame() };
        let filter =
            unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &excluded) };
        let scale = unsafe { filter.pointPixelScale() } as f64;
        let scale = if scale > 0.0 { scale } else { 1.0 };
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
        let stream = unsafe {
            SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &config,
                Some(ProtocolObject::from_ref(&*sink)),
            )
        };
        if unsafe {
            stream.addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*sink),
                SCStreamOutputType::Screen,
                None,
            )
        }
        .is_err()
        {
            continue;
        }
        let started = latest.clone();
        let block = RcBlock::new(move |err: *mut NSError| {
            if !err.is_null() {
                started.stopped.store(true, Ordering::Relaxed);
            }
        });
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
    crate::diag::trace::mark_with(|| {
        format!(
            "  watching {} display(s), leaving out {} overlay(s)",
            eyes.len(),
            excluded_ids.len()
        )
    });
    let previous = watch().replace(Watch {
        session,
        eyes,
        menu_bars: census.menu_bars,
    });
    stop(previous.map(|w| w.eyes));
}

pub fn end(session: u64) {
    let ended = {
        let mut watch = watch();
        if watch.as_ref().is_some_and(|w| w.session == session) {
            watch.take()
        } else {
            None
        }
    };
    stop(ended.map(|w| w.eyes));
}

pub fn end_any() {
    let ended = watch().take();
    stop(ended.map(|w| w.eyes));
}

pub fn selection(area: [f64; 4]) {
    let eyes = {
        let mut watch = watch();
        match watch.as_mut() {
            Some(w) if !w.eyes.is_empty() && w.menu_bars.iter().any(|bar| platform::screen::overlaps(*bar, area)) => {
                std::mem::take(&mut w.eyes)
            }
            _ => return,
        }
    };
    crate::diag::trace::mark("  the selection reached a menu bar: no longer watching");
    stop(Some(eyes));
}

pub fn settle(area: [f64; 4]) {
    let stopped = *STOPPED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(left) = stopped.and_then(|at| INDICATOR_CLEARS.checked_sub(at.elapsed())) else {
        return;
    };
    if platform::screen::census()
        .menu_bars
        .iter()
        .any(|bar| platform::screen::overlaps(*bar, area))
    {
        crate::diag::trace::mark_with(|| {
            format!("  waiting {} ms for the recording indicator to go", left.as_millis())
        });
        std::thread::sleep(left);
    }
}

fn stop(eyes: Option<Vec<Eye>>) {
    for eye in eyes.into_iter().flatten() {
        let Eye {
            stream, _sink, latest, ..
        } = eye;
        latest.stopped.store(true, Ordering::Relaxed);
        *STOPPED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        let keep = (SendPtr(stream.0.clone()), _sink);
        let block = RcBlock::new(move |_: *mut NSError| {
            let _ = &keep;
        });
        unsafe { stream.0.stopCaptureWithCompletionHandler(Some(&block)) };
    }
}

fn eye_for(watch: &Watch, area: [f64; 4]) -> Option<&Eye> {
    let overlap = |eye: &Eye| {
        let f = eye.frame;
        let w = (area[0] + area[2]).min(f[0] + f[2]) - area[0].max(f[0]);
        let h = (area[1] + area[3]).min(f[1] + f[3]) - area[1].max(f[1]);
        w.max(0.0) * h.max(0.0)
    };
    watch
        .eyes
        .iter()
        .max_by(|a, b| overlap(a).total_cmp(&overlap(b)))
        .filter(|eye| overlap(eye) > 0.0)
}

fn frame_for(watch: &Watch, area: [f64; 4]) -> Option<(&Eye, Frame)> {
    let eye = eye_for(watch, area)?;
    if platform::screen::display_bounds(eye.display) != eye.frame
        || !platform::screen::census()
            .own
            .iter()
            .all(|id| eye.excluded.contains(id))
    {
        crate::diag::trace::mark("  the live frame can't be used");
        return None;
    }
    Some((eye, eye.latest.frame()?))
}

fn with_pixels<T>(frame: &Frame, read: impl FnOnce(*const u8, usize, usize, usize) -> Option<T>) -> Option<T> {
    unsafe {
        if CVPixelBufferLockBaseAddress(frame.0, LOCK_READ_ONLY) != 0 {
            return None;
        }
        let base = CVPixelBufferGetBaseAddress(frame.0);
        let (stride, w, h) = (
            CVPixelBufferGetBytesPerRow(frame.0),
            CVPixelBufferGetWidth(frame.0),
            CVPixelBufferGetHeight(frame.0),
        );
        let out = if base.is_null() || w == 0 || h == 0 || stride < w * 4 {
            None
        } else {
            read(base, stride, w, h)
        };
        CVPixelBufferUnlockBaseAddress(frame.0, LOCK_READ_ONLY);
        out
    }
}

pub fn grab(area: [f64; 4]) -> Option<Shot> {
    selection(area);
    let guard = watch();
    let (eye, frame) = frame_for(guard.as_ref()?, area)?;
    cut(eye.frame, &frame, area)
}

pub fn active() -> bool {
    watch().as_ref().is_some_and(|w| !w.eyes.is_empty())
}

pub enum Fresh {
    New(Shot),
    Same,
    Gone,
}

pub fn fresh(area: [f64; 4], seen: &mut u64) -> Fresh {
    let guard = watch();
    let Some(eye) = guard.as_ref().and_then(|w| eye_for(w, area)) else {
        return Fresh::Gone;
    };
    if eye.latest.stopped.load(Ordering::Relaxed) {
        return Fresh::Gone;
    }
    let count = eye.latest.count.load(Ordering::Relaxed);
    if count == *seen {
        return Fresh::Same;
    }
    let Some((eye, frame)) = guard.as_ref().and_then(|w| frame_for(w, area)) else {
        return Fresh::Gone;
    };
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

fn cut(f: [f64; 4], frame: &Frame, area: [f64; 4]) -> Option<Shot> {
    with_pixels(frame, |base, stride, w, h| {
        let scale = w as f64 / f[2];
        let x0 = ((area[0].max(f[0]) - f[0]) * scale).round();
        let y0 = ((area[1].max(f[1]) - f[1]) * scale).round();
        let x1 = (((area[0] + area[2]).min(f[0] + f[2]) - f[0]) * scale).round();
        let y1 = (((area[1] + area[3]).min(f[1] + f[3]) - f[1]) * scale).round();
        let (px, py) = ((x0 as usize).min(w - 1), (y0 as usize).min(h - 1));
        let (pw, ph) = (
            ((x1 - x0).max(1.0) as usize).min(w - px),
            ((y1 - y0).max(1.0) as usize).min(h - py),
        );
        let mut buffer = Shot::buffer(pw * ph * 4);
        for (row, out) in Shot::pixels_mut(&mut buffer).chunks_exact_mut(pw * 4).enumerate() {
            let line = unsafe { std::slice::from_raw_parts(base.add((py + row) * stride + px * 4), pw * 4) };
            for (o, i) in out.as_chunks_mut::<4>().0.iter_mut().zip(line.as_chunks::<4>().0) {
                o.copy_from_slice(&[i[2], i[1], i[0], 255]);
            }
        }
        Some(Shot::from_shared(pw as u32, ph as u32, buffer, scale as f32, true))
    })
}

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
                        let line = unsafe { std::slice::from_raw_parts(base.add(row * stride), w * 4) };
                        luma.extend(
                            line.as_chunks::<4>()
                                .0
                                .iter()
                                .map(|px| crate::capture::shot::luma(px[2], px[1], px[0])),
                        );
                    }
                    Some((w, h, (w as f64 / points) as f32, luma))
                });
            }
            guard.as_ref().filter(|w| !w.eyes.is_empty())?;
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}
