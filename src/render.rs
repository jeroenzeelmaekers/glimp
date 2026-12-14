//! Full-resolution export: draws a capture and its annotations with CoreGraphics and CoreText,
//! at the capture's own pixel size, whatever size the editor showed it at.

#![allow(unsafe_code)]

use std::ffi::c_void;

use objc2_core_foundation::{CGPoint, CGRect, CGSize};

use crate::annot::{self, Annotation, Tool};
use std::sync::Arc;

use crate::platform::unpremultiply;
use crate::shot::Shot;

type Ctx = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGAffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}


#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bpc: usize, bpr: usize, space: *mut c_void, info: u32) -> Ctx;
    fn CGContextRelease(ctx: Ctx);
    fn CGContextTranslateCTM(ctx: Ctx, tx: f64, ty: f64);
    fn CGContextScaleCTM(ctx: Ctx, sx: f64, sy: f64);
    fn CGContextSaveGState(ctx: Ctx);
    fn CGContextRestoreGState(ctx: Ctx);
    fn CGContextSetRGBStrokeColor(ctx: Ctx, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetRGBFillColor(ctx: Ctx, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetLineWidth(ctx: Ctx, width: f64);
    fn CGContextSetLineCap(ctx: Ctx, cap: i32);
    fn CGContextSetLineJoin(ctx: Ctx, join: i32);
    fn CGContextBeginPath(ctx: Ctx);
    fn CGContextMoveToPoint(ctx: Ctx, x: f64, y: f64);
    fn CGContextAddLineToPoint(ctx: Ctx, x: f64, y: f64);
    fn CGContextClosePath(ctx: Ctx);
    fn CGContextStrokePath(ctx: Ctx);
    fn CGContextFillPath(ctx: Ctx);
    fn CGContextAddEllipseInRect(ctx: Ctx, rect: CGRect);
    fn CGContextAddRect(ctx: Ctx, rect: CGRect);
    fn CGContextFillRect(ctx: Ctx, rect: CGRect);
    fn CGContextSetTextMatrix(ctx: Ctx, t: CGAffineTransform);
    fn CGContextSetTextPosition(ctx: Ctx, x: f64, y: f64);
    fn CGContextSetShouldAntialias(ctx: Ctx, on: bool);
    fn CGContextEOFillPath(ctx: Ctx);
    fn CGContextClip(ctx: Ctx);
    fn CGContextAddArcToPoint(ctx: Ctx, x1: f64, y1: f64, x2: f64, y2: f64, radius: f64);
    fn CGContextDrawImage(ctx: Ctx, rect: CGRect, image: *const c_void);
    fn CGImageRelease(image: *const c_void);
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
    fn CGGradientCreateWithColorComponents(space: *mut c_void, components: *const f64, locations: *const f64, count: usize) -> *const c_void;
    fn CGGradientRelease(gradient: *const c_void);
    fn CGContextDrawLinearGradient(ctx: Ctx, gradient: *const c_void, start: CGPoint, end: CGPoint, options: u32);
    fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> *const c_void;
    fn CGColorRelease(color: *const c_void);
    fn CGContextSetShadowWithColor(ctx: Ctx, offset: CGSize, blur: f64, color: *const c_void);
    static kCGColorSpaceSRGB: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFStringCreateWithBytes(alloc: *const c_void, bytes: *const u8, len: isize, encoding: u32, external: bool) -> *const c_void;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFAttributedStringCreate(alloc: *const c_void, string: *const c_void, attributes: *const c_void) -> *const c_void;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    static kCFBooleanTrue: *const c_void;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTFontCreateUIFontForLanguage(ui_type: u32, size: f64, language: *const c_void) -> *const c_void;
    fn CTLineCreateWithAttributedString(string: *const c_void) -> *const c_void;
    fn CTLineDraw(line: *const c_void, ctx: Ctx);
    fn CTLineGetTypographicBounds(line: *const c_void, ascent: *mut f64, descent: *mut f64, leading: *mut f64) -> f64;
    fn CTFontGetAscent(font: *const c_void) -> f64;
    fn CTFontGetDescent(font: *const c_void) -> f64;
    static kCTFontAttributeName: *const c_void;
    static kCTForegroundColorFromContextAttributeName: *const c_void;
}

const ALPHA_PREMULTIPLIED_LAST: u32 = 1;
/// `kCGImageAlphaLast` (straight alpha, which an image may have though a context may not) and
/// `kCGImageAlphaNoneSkipLast`.
const ALPHA_LAST: u32 = 3;
const ALPHA_NONE_SKIP_LAST: u32 = 5;
const UTF8: u32 = 0x0800_0100;
const CAP_ROUND: i32 = 1;
const JOIN_ROUND: i32 = 1;
const JOIN_MITER: i32 = 0;
/// `kCTFontUIFontEmphasizedSystem`: the bold system font.
const UI_FONT_EMPHASIZED: u32 = 3;

fn cg_rect([x, y, w, h]: [f32; 4]) -> CGRect {
    CGRect { origin: CGPoint { x: x as f64, y: y as f64 }, size: CGSize { width: w as f64, height: h as f64 } }
}

fn channels(c: [u8; 3]) -> (f64, f64, f64) {
    (c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0)
}

/// One line of bold system text, ready to measure and draw.
struct Line {
    line: *const c_void,
    font: *const c_void,
}

impl Line {
    fn new(text: &str, size: f32) -> Option<Line> {
        // SAFETY: every Create call is checked and released in `Drop`; the dictionary retains
        // its keys and values through the CFType callbacks.
        unsafe {
            let font = CTFontCreateUIFontForLanguage(UI_FONT_EMPHASIZED, size as f64, std::ptr::null());
            let string = CFStringCreateWithBytes(std::ptr::null(), text.as_ptr(), text.len() as isize, UTF8, false);
            if font.is_null() || string.is_null() {
                return None;
            }
            let keys = [kCTFontAttributeName, kCTForegroundColorFromContextAttributeName];
            let values = [font, kCFBooleanTrue];
            let attrs = CFDictionaryCreate(std::ptr::null(), keys.as_ptr(), values.as_ptr(), 2, (&raw const kCFTypeDictionaryKeyCallBacks).cast(), (&raw const kCFTypeDictionaryValueCallBacks).cast());
            let attributed = CFAttributedStringCreate(std::ptr::null(), string, attrs);
            let line = CTLineCreateWithAttributedString(attributed);
            CFRelease(attributed);
            CFRelease(attrs);
            CFRelease(string);
            Some(Line { line, font })
        }
    }

    fn width(&self) -> f64 {
        // SAFETY: the line is valid; null out-pointers are allowed.
        unsafe { CTLineGetTypographicBounds(self.line, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }
    }

    fn ascent(&self) -> f64 {
        // SAFETY: the font is valid.
        unsafe { CTFontGetAscent(self.font) }
    }

    fn descent(&self) -> f64 {
        // SAFETY: the font is valid.
        unsafe { CTFontGetDescent(self.font) }
    }

    /// Draws with the baseline starting at `(x, y)` in the flipped (top-left origin) space.
    fn draw(&self, ctx: Ctx, x: f64, y: f64) {
        // SAFETY: the context and line are valid. The text matrix un-flips glyphs in a context
        // whose y axis points down.
        unsafe {
            CGContextSetTextMatrix(ctx, CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: 0.0 });
            CGContextSetTextPosition(ctx, x, y);
            CTLineDraw(self.line, ctx);
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        // SAFETY: both were created in `new` and are released once.
        unsafe {
            CFRelease(self.line);
            CFRelease(self.font);
        }
    }
}

/// The size of `text` set in the bold system font at `size`, as the export draws it.
pub fn text_size(text: &str, size: f32) -> (f32, f32) {
    let lines = text.lines().count().max(1);
    let width = text.lines().filter_map(|l| Line::new(l, size)).map(|l| l.width()).fold(0.0, f64::max);
    (width as f32, lines as f32 * line_height(size))
}

/// The line height the editor and the export both use for text of `size`.
pub fn line_height(size: f32) -> f32 {
    (size * 1.22).round()
}

unsafe fn polyline(ctx: Ctx, points: &[[f32; 2]], close: bool) {
    // SAFETY: the caller passes a valid context.
    unsafe {
        CGContextBeginPath(ctx);
        for (i, p) in points.iter().enumerate() {
            if i == 0 {
                CGContextMoveToPoint(ctx, p[0] as f64, p[1] as f64);
            } else {
                CGContextAddLineToPoint(ctx, p[0] as f64, p[1] as f64);
            }
        }
        if close {
            CGContextClosePath(ctx);
        }
    }
}

unsafe fn draw(ctx: Ctx, a: &Annotation, shot: &Shot, buf: *mut u8) {
    let (r, g, b) = channels(a.color);
    // SAFETY: the caller passes a valid context whose bitmap is `buf` (`shot.width × shot.height`
    // RGBA, which `annot::blurred` stays inside); every drawing call is bracketed by a saved
    // graphics state.
    unsafe {
        CGContextSaveGState(ctx);
        CGContextSetRGBStrokeColor(ctx, r, g, b, 1.0);
        CGContextSetRGBFillColor(ctx, r, g, b, 1.0);
        CGContextSetLineWidth(ctx, a.width as f64);
        CGContextSetLineCap(ctx, CAP_ROUND);
        CGContextSetLineJoin(ctx, JOIN_ROUND);
        match a.tool {
            Tool::Arrow => {
                let (shaft_end, head) = annot::arrow(a.a, a.b, a.width);
                polyline(ctx, &[a.a, shaft_end], false);
                CGContextStrokePath(ctx);
                polyline(ctx, &head, true);
                CGContextFillPath(ctx);
            }
            Tool::Line => {
                polyline(ctx, &[a.a, a.b], false);
                CGContextStrokePath(ctx);
            }
            Tool::Pen => {
                polyline(ctx, &a.points, false);
                CGContextStrokePath(ctx);
            }
            Tool::Rect => {
                CGContextSetLineJoin(ctx, JOIN_MITER);
                CGContextBeginPath(ctx);
                CGContextAddRect(ctx, cg_rect(a.rect()));
                if a.filled { CGContextFillPath(ctx) } else { CGContextStrokePath(ctx) }
            }
            Tool::Ellipse => {
                CGContextBeginPath(ctx);
                CGContextAddEllipseInRect(ctx, cg_rect(a.rect()));
                if a.filled { CGContextFillPath(ctx) } else { CGContextStrokePath(ctx) }
            }
            Tool::Blur => {
                // Blurred from the capture itself and written straight into the bitmap: the
                // context draws synchronously, so the two never interleave.
                if let Some(([x, y, w, h], pixels)) = annot::blurred(shot, a.rect()) {
                    let stride = shot.width as usize * 4;
                    for row in 0..h {
                        let from = pixels[row * w * 4..(row + 1) * w * 4].as_ptr();
                        std::ptr::copy_nonoverlapping(from, buf.add((y + row) * stride + x * 4), w * 4);
                    }
                }
            }
            // Spotlights are drawn together in `flatten`; the other two are tools, not marks.
            Tool::Spotlight | Tool::Select | Tool::Crop => {}
            Tool::Highlight => {
                CGContextSetRGBFillColor(ctx, r, g, b, annot::HIGHLIGHT_ALPHA as f64);
                CGContextFillRect(ctx, cg_rect(a.rect()));
            }
            Tool::Pixelate => {
                // Cells are flat squares on whole points: fill them without antialiasing so
                // neighbours meet exactly.
                let (x, y, cols, rows, cells) = annot::mosaic(shot, a.rect());
                CGContextSetShouldAntialias(ctx, false);
                for row in 0..rows {
                    for col in 0..cols {
                        let c = &cells[((row * cols + col) * 4) as usize..];
                        CGContextSetRGBFillColor(ctx, c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, 1.0);
                        let cell = annot::PIXEL_CELL;
                        CGContextFillRect(ctx, cg_rect([x + col as f32 * cell, y + row as f32 * cell, cell, cell]));
                    }
                }
            }
            Tool::Text => {
                let size = a.font_size();
                for (i, text) in a.text.lines().enumerate() {
                    if let Some(line) = Line::new(text, size) {
                        // Centre the glyphs' ascent-to-descent span in the line box, as the editor does.
                        let lh = line_height(size) as f64;
                        let top = a.a[1] as f64 + i as f64 * lh;
                        let baseline = top + (lh - (line.ascent() + line.descent())) / 2.0 + line.ascent();
                        line.draw(ctx, a.a[0] as f64, baseline);
                    }
                }
            }
            Tool::Counter => {
                let radius = a.counter_radius();
                CGContextBeginPath(ctx);
                CGContextAddEllipseInRect(ctx, cg_rect([a.a[0] - radius, a.a[1] - radius, radius * 2.0, radius * 2.0]));
                CGContextFillPath(ctx);
                let ink = counter_ink(a.color);
                CGContextSetRGBFillColor(ctx, ink, ink, ink, 1.0);
                let size = radius * 1.05;
                if let Some(line) = Line::new(&a.number.to_string(), size) {
                    let x = a.a[0] as f64 - line.width() / 2.0;
                    let baseline = a.a[1] as f64 + (line.ascent() - line.descent()) / 2.0;
                    line.draw(ctx, x, baseline);
                }
            }
        }
        CGContextRestoreGState(ctx);
    }
}

/// White numerals on a dark badge, black on a light one: 1.0 or 0.0.
pub fn counter_ink(color: [u8; 3]) -> f64 {
    let luma = 0.299 * color[0] as f64 + 0.587 * color[1] as f64 + 0.114 * color[2] as f64;
    if luma > 170.0 { 0.0 } else { 1.0 }
}

/// `shot` with `annotations` drawn over it, at the capture's full resolution.
pub fn flatten(shot: &Shot, annotations: &[Annotation]) -> Result<Shot, String> {
    let (w, h) = (shot.width as usize, shot.height as usize);
    // Start from the capture, premultiplied as the bitmap context expects.
    let mut buf = premultiplied(shot);
    let pixels = Shot::pixels_mut(&mut buf);
    // SAFETY: the context draws into `buf`, which outlives it; the colour space is released
    // after the context retains it.
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(pixels.as_mut_ptr().cast(), w, h, 8, w * 4, space, ALPHA_PREMULTIPLIED_LAST);
        CGColorSpaceRelease(space);
        if ctx.is_null() {
            return Err("could not allocate a bitmap for the export".into());
        }
        // Work in image points with a top-left origin.
        CGContextTranslateCTM(ctx, 0.0, h as f64);
        CGContextScaleCTM(ctx, shot.scale as f64, -(shot.scale as f64));
        // Redactions first, then the spotlight's dimming, then the marks: the editor's order.
        for a in annotations.iter().filter(|a| a.tool.layer() == 0) {
            draw(ctx, a, shot, pixels.as_mut_ptr());
        }
        if annotations.iter().any(|a| a.tool == Tool::Spotlight) {
            // The whole image, minus each spotlight, by the even-odd rule.
            let (iw, ih) = shot.point_size();
            CGContextBeginPath(ctx);
            CGContextAddRect(ctx, cg_rect([0.0, 0.0, iw, ih]));
            for a in annotations.iter().filter(|a| a.tool == Tool::Spotlight) {
                CGContextAddRect(ctx, cg_rect(a.rect()));
            }
            CGContextSetRGBFillColor(ctx, 0.0, 0.0, 0.0, annot::SPOTLIGHT_DIM as f64);
            CGContextEOFillPath(ctx);
        }
        for a in annotations.iter().filter(|a| a.tool.layer() == 2) {
            draw(ctx, a, shot, pixels.as_mut_ptr());
        }
        CGContextRelease(ctx);
    }
    // Marks are drawn over the capture, so one with no transparency still has none.
    if !shot.opaque {
        unpremultiply(pixels);
    }
    Ok(Shot::from_shared(shot.width, shot.height, buf, shot.scale, shot.opaque))
}

/// A background behind the capture: a gradient with padding, rounded corners and a shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    /// An index into `BACKDROPS`.
    pub preset: usize,
    /// Space around the capture, in image points.
    pub padding: f32,
    pub radius: f32,
    pub shadow: bool,
}

impl Default for Backdrop {
    fn default() -> Backdrop {
        Backdrop { preset: 0, padding: PADDINGS[1], radius: 10.0, shadow: true }
    }
}

/// Name, then the colours at the top-left and bottom-right.
pub const BACKDROPS: [(&str, [u8; 3], [u8; 3]); 7] = [
    ("Ocean", [0x21, 0x93, 0xB0], [0x6D, 0xD5, 0xED]),
    ("Sunset", [0xFF, 0x7E, 0x5F], [0xFE, 0xB4, 0x7B]),
    ("Grape", [0x8E, 0x2D, 0xE2], [0x4A, 0x00, 0xE0]),
    ("Mint", [0x11, 0x99, 0x8E], [0x38, 0xEF, 0x7D]),
    ("Rose", [0xEC, 0x00, 0x8C], [0xFC, 0x67, 0x67]),
    ("Slate", [0x23, 0x25, 0x26], [0x41, 0x43, 0x45]),
    ("White", [0xFF, 0xFF, 0xFF], [0xF2, 0xF2, 0xF7]),
];
pub const PADDINGS: [f32; 3] = [24.0, 48.0, 80.0];
/// The shadow under the capture: offset down, blur radius (as `CALayer.shadowRadius`), opacity.
pub const BACKDROP_SHADOW: (f32, f32, f32) = (10.0, 22.0, 0.35);
/// The gradient's direction, CSS-style: 135° runs from the top-left to the bottom-right.
pub const BACKDROP_ANGLE: f32 = 2.356_194_5;

/// The gradient as evenly spaced stops, blended in sRGB. The editor and the export both use
/// these, so they agree whatever space each interpolates in between stops.
pub fn backdrop_stops(preset: usize) -> Vec<(f32, [u8; 3])> {
    let (_, from, to) = BACKDROPS[preset % BACKDROPS.len()];
    (0..=8)
        .map(|i| {
            let t = i as f32 / 8.0;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
            (t, [mix(from[0], to[0]), mix(from[1], to[1]), mix(from[2], to[2])])
        })
        .collect()
}

/// Where a CSS-style gradient line at `angle` starts and ends in a `w × h` box (top-left origin).
pub fn gradient_line(angle: f32, w: f32, h: f32) -> ([f32; 2], [f32; 2]) {
    let (dx, dy) = (angle.sin(), -angle.cos());
    let half = ((w * dx).abs() + (h * dy).abs()) / 2.0;
    ([w / 2.0 - dx * half, h / 2.0 - dy * half], [w / 2.0 + dx * half, h / 2.0 + dy * half])
}

/// A copy of the shot's pixels, premultiplied as a bitmap context expects, in an allocation a
/// new shot can keep. A capture with no transparency is the same either way.
fn premultiplied(shot: &Shot) -> Arc<[u8]> {
    let mut buf: Arc<[u8]> = Arc::from(&shot.rgba[..]);
    if !shot.opaque {
        for px in Shot::pixels_mut(&mut buf).chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a != 255 {
                px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
            }
        }
    }
    buf
}

unsafe fn bitmap(buf: &mut [u8], w: usize, h: usize) -> Ctx {
    // SAFETY: the caller keeps `buf` (`w × h` RGBA) alive for as long as the context.
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 8, w * 4, space, ALPHA_PREMULTIPLIED_LAST);
        CGColorSpaceRelease(space);
        ctx
    }
}

unsafe fn rounded_rect(ctx: Ctx, [x, y, w, h]: [f64; 4], r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    // SAFETY: the caller passes a valid context.
    unsafe {
        CGContextBeginPath(ctx);
        CGContextMoveToPoint(ctx, x + r, y);
        CGContextAddArcToPoint(ctx, x + w, y, x + w, y + h, r);
        CGContextAddArcToPoint(ctx, x + w, y + h, x, y + h, r);
        CGContextAddArcToPoint(ctx, x, y + h, x, y, r);
        CGContextAddArcToPoint(ctx, x, y, x + w, y, r);
        CGContextClosePath(ctx);
    }
}

/// `image` centred on `backdrop`: the gradient, then the shadow, then the capture clipped to
/// its rounded corners.
pub fn with_backdrop(image: &Shot, backdrop: &Backdrop) -> Result<Shot, String> {
    let scale = image.scale as f64;
    let pad = (backdrop.padding as f64 * scale).round();
    let (iw, ih) = (image.width as f64, image.height as f64);
    let (w, h) = ((iw + 2.0 * pad) as usize, (ih + 2.0 * pad) as usize);
    let mut buf = Shot::buffer(w * h * 4);
    // SAFETY: the context draws into `buf`, and the picture reads the capture's own pixels
    // where they are (straight alpha is something an image may have); both outlive their use
    // here, and every Create is released.
    unsafe {
        let ctx = bitmap(Shot::pixels_mut(&mut buf), w, h);
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let provider = CGDataProviderCreateWithData(std::ptr::null_mut(), image.rgba.as_ptr().cast(), image.rgba.len(), std::ptr::null());
        let alpha = if image.opaque { ALPHA_NONE_SKIP_LAST } else { ALPHA_LAST };
        let picture = CGImageCreate(image.width as usize, image.height as usize, 8, 32, image.width as usize * 4, space, alpha, provider, std::ptr::null(), false, 0);
        CGDataProviderRelease(provider);
        CGColorSpaceRelease(space);
        if ctx.is_null() || picture.is_null() {
            return Err("could not allocate a bitmap for the background".into());
        }
        // Device pixels with a top-left origin.
        CGContextTranslateCTM(ctx, 0.0, h as f64);
        CGContextScaleCTM(ctx, 1.0, -1.0);

        let stops = backdrop_stops(backdrop.preset);
        let components: Vec<f64> = stops.iter().flat_map(|(_, c)| [c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, 1.0]).collect();
        let locations: Vec<f64> = stops.iter().map(|(t, _)| *t as f64).collect();
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let gradient = CGGradientCreateWithColorComponents(space, components.as_ptr(), locations.as_ptr(), stops.len());
        CGColorSpaceRelease(space);
        let (from, to) = gradient_line(BACKDROP_ANGLE, w as f32, h as f32);
        let point = |p: [f32; 2]| CGPoint { x: p[0] as f64, y: p[1] as f64 };
        // Extend past both ends so rounding never leaves an unpainted edge.
        CGContextDrawLinearGradient(ctx, gradient, point(from), point(to), 3);
        CGGradientRelease(gradient);

        let frame = [pad, pad, iw, ih];
        let radius = backdrop.radius as f64 * scale;
        if backdrop.shadow {
            let (dy, blur, alpha) = BACKDROP_SHADOW;
            let color = CGColorCreateSRGB(0.0, 0.0, 0.0, alpha as f64);
            CGContextSaveGState(ctx);
            // Shadow offsets ignore the flip: negative is down. A Gaussian of standard
            // deviation `blur` is a CoreGraphics blur of twice that.
            CGContextSetShadowWithColor(ctx, CGSize { width: 0.0, height: -(dy as f64) * scale }, blur as f64 * 2.0 * scale, color);
            CGContextSetRGBFillColor(ctx, 0.0, 0.0, 0.0, 1.0);
            rounded_rect(ctx, frame, radius);
            CGContextFillPath(ctx);
            CGContextRestoreGState(ctx);
            CGColorRelease(color);
        }
        CGContextSaveGState(ctx);
        rounded_rect(ctx, frame, radius);
        CGContextClip(ctx);
        // Images draw bottom-up: flip back locally.
        CGContextTranslateCTM(ctx, pad, pad + ih);
        CGContextScaleCTM(ctx, 1.0, -1.0);
        CGContextDrawImage(ctx, CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: iw, height: ih } }, picture);
        CGContextRestoreGState(ctx);

        CGImageRelease(picture);
        CGContextRelease(ctx);
    }
    // The gradient covers every pixel, so the result has no transparency to un-premultiply.
    Ok(Shot::from_shared(w as u32, h as u32, buf, image.scale, true))
}

/// The finished image: annotations flattened, then cropped, then set on its background.
pub fn export(shot: &Shot, annotations: &[Annotation], crop: Option<[f32; 4]>, backdrop: Option<&Backdrop>) -> Result<Shot, String> {
    let mut out = flatten(shot, annotations)?;
    if let Some(rect) = crop.and_then(|c| annot::pixel_rect(shot, c)) {
        out = out.crop(rect);
    }
    match backdrop {
        Some(backdrop) => with_backdrop(&out, backdrop),
        None => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(w: u32, h: u32, scale: f32) -> Shot {
        Shot::new(w, h, vec![255; (w * h * 4) as usize], scale)
    }

    fn pixel(s: &Shot, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * s.width + x) * 4) as usize;
        [s.rgba[o], s.rgba[o + 1], s.rgba[o + 2], s.rgba[o + 3]]
    }

    fn close(a: [u8; 4], b: [u8; 3]) -> bool {
        a[..3].iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= 6)
    }

    #[test]
    fn no_annotations_leaves_the_image_alone() {
        let s = white(20, 10, 1.0);
        let out = flatten(&s, &[]).unwrap();
        assert_eq!(&out.rgba[..], &s.rgba[..]);
    }

    #[test]
    fn a_line_is_drawn_in_its_colour_at_the_top_left_origin() {
        let s = white(100, 60, 1.0);
        let mut line = Annotation::new(Tool::Line, [10.0, 10.0], [255, 0, 0], 6.0);
        line.b = [90.0, 10.0];
        let out = flatten(&s, &[line]).unwrap();
        assert!(close(pixel(&out, 50, 10), [255, 0, 0]), "on the line: {:?}", pixel(&out, 50, 10));
        assert!(close(pixel(&out, 50, 50), [255, 255, 255]), "far below it: {:?}", pixel(&out, 50, 50));
    }

    #[test]
    fn coordinates_are_points_not_pixels() {
        // At 2× a line at y = 10 pt lands on pixel row 20.
        let s = white(200, 120, 2.0);
        let mut line = Annotation::new(Tool::Line, [10.0, 10.0], [0, 0, 255], 6.0);
        line.b = [90.0, 10.0];
        let out = flatten(&s, &[line]).unwrap();
        assert!(close(pixel(&out, 100, 20), [0, 0, 255]), "{:?}", pixel(&out, 100, 20));
        assert!(close(pixel(&out, 100, 100), [255, 255, 255]));
    }

    #[test]
    fn a_rectangle_is_an_outline() {
        let s = white(100, 100, 1.0);
        let mut r = Annotation::new(Tool::Rect, [20.0, 20.0], [0, 128, 0], 4.0);
        r.b = [80.0, 80.0];
        let out = flatten(&s, &[r]).unwrap();
        assert!(close(pixel(&out, 50, 20), [0, 128, 0]), "top edge: {:?}", pixel(&out, 50, 20));
        assert!(close(pixel(&out, 20, 50), [0, 128, 0]), "left edge");
        assert!(pixel(&out, 50, 50)[0] > 200, "the middle stays clear: {:?}", pixel(&out, 50, 50));
    }

    #[test]
    fn the_highlighter_tints_without_hiding() {
        let s = white(60, 60, 1.0);
        let mut hl = Annotation::new(Tool::Highlight, [10.0, 10.0], [255, 204, 0], 4.0);
        hl.b = [50.0, 50.0];
        let out = flatten(&s, &[hl]).unwrap();
        let p = pixel(&out, 30, 30);
        assert!(p[0] > 240 && p[2] > 120 && p[2] < 200, "yellow over white, partly through: {p:?}");
    }

    #[test]
    fn pixelate_flattens_detail_into_cells() {
        // Vertical black and white stripes one pixel wide average to mid grey.
        let mut px = Vec::new();
        for _ in 0..40 {
            for x in 0..40 {
                let v = if x % 2 == 0 { 0 } else { 255 };
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let s = Shot::new(40, 40, px, 1.0);
        let mut p = Annotation::new(Tool::Pixelate, [0.0, 0.0], [0, 0, 0], 2.0);
        p.b = [20.0, 20.0];
        let out = flatten(&s, &[p]).unwrap();
        let inside = pixel(&out, 5, 5);
        assert!((inside[0] as i32 - 127).abs() <= 3, "a cell is its average: {inside:?}");
        assert_eq!(pixel(&out, 5, 5), pixel(&out, 6, 5), "neighbouring pixels in a cell match");
        assert_eq!(pixel(&out, 30, 30)[0], 0, "outside the region the stripes remain");
        assert_eq!(pixel(&out, 31, 30)[0], 255);
    }

    #[test]
    fn text_and_counters_leave_ink() {
        let s = white(200, 80, 1.0);
        let mut t = Annotation::new(Tool::Text, [10.0, 10.0], [255, 0, 0], 4.0);
        t.text = "Hello".into();
        let mut c = Annotation::new(Tool::Counter, [160.0, 40.0], [0, 122, 255], 4.0);
        c.number = 3;
        let out = flatten(&s, &[t, c]).unwrap();
        let reddish = (0..200 * 80).filter(|i| {
            let p = &out.rgba[i * 4..i * 4 + 4];
            p[0] > 200 && p[1] < 80 && p[2] < 80
        });
        assert!(reddish.count() > 100, "the text drew red glyph pixels");
        assert!(close(pixel(&out, 150, 40), [0, 122, 255]), "the badge is filled: {:?}", pixel(&out, 150, 40));
    }

    fn boxed(tool: Tool, a: [f32; 2], b: [f32; 2], color: [u8; 3]) -> Annotation {
        let mut ann = Annotation::new(tool, a, color, 4.0);
        ann.b = b;
        ann
    }

    #[test]
    fn a_filled_rectangle_is_solid() {
        let s = white(100, 100, 1.0);
        let mut r = boxed(Tool::Rect, [20.0, 20.0], [80.0, 80.0], [0, 128, 0]);
        r.filled = true;
        let out = flatten(&s, &[r]).unwrap();
        assert!(close(pixel(&out, 50, 50), [0, 128, 0]), "{:?}", pixel(&out, 50, 50));
    }

    #[test]
    fn the_spotlight_dims_everything_but_its_region() {
        let s = white(100, 100, 1.0);
        let out = flatten(&s, &[boxed(Tool::Spotlight, [20.0, 20.0], [60.0, 60.0], [0, 0, 0])]).unwrap();
        assert_eq!(pixel(&out, 40, 40), [255, 255, 255, 255], "inside is untouched");
        let outside = pixel(&out, 80, 80)[0];
        assert!((outside as f32 - 255.0 * (1.0 - annot::SPOTLIGHT_DIM)).abs() < 4.0, "outside is dimmed: {outside}");
    }

    #[test]
    fn marks_are_drawn_over_the_spotlight_and_redactions_under_it() {
        let s = white(100, 100, 1.0);
        let mut line = boxed(Tool::Line, [70.0, 90.0], [95.0, 90.0], [255, 0, 0]);
        line.width = 6.0;
        // Listed before the spotlight, yet it stays full-strength red in the dimmed area.
        let out = flatten(&s, &[line, boxed(Tool::Spotlight, [10.0, 10.0], [50.0, 50.0], [0, 0, 0])]).unwrap();
        assert!(close(pixel(&out, 82, 90), [255, 0, 0]), "{:?}", pixel(&out, 82, 90));
    }

    #[test]
    fn blur_softens_inside_its_region_only() {
        let mut px = Vec::new();
        for _ in 0..60 {
            for x in 0..60 {
                let v = if x % 2 == 0 { 0 } else { 255 };
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let s = Shot::new(60, 60, px, 1.0);
        let out = flatten(&s, &[boxed(Tool::Blur, [0.0, 0.0], [30.0, 60.0], [0, 0, 0])]).unwrap();
        let inside = pixel(&out, 12, 30)[0];
        assert!((inside as i32 - 127).abs() < 20, "stripes blur to grey: {inside}");
        assert_eq!((pixel(&out, 50, 30)[0], pixel(&out, 51, 30)[0]), (0, 255), "outside they remain");
    }

    #[test]
    fn export_crops_in_points() {
        let s = white(200, 100, 2.0);
        let out = export(&s, &[], Some([10.0, 5.0, 50.0, 20.0]), None).unwrap();
        assert_eq!((out.width, out.height), (100, 40));
    }

    #[test]
    fn a_backdrop_pads_rounds_and_shades() {
        let s = white(100, 60, 2.0);
        let b = Backdrop { preset: 2, padding: 20.0, radius: 8.0, shadow: true };
        let out = export(&s, &[], None, Some(&b)).unwrap();
        assert_eq!((out.width, out.height), (100 + 80, 60 + 80), "20 pt of padding at 2× on each side");
        assert_eq!(pixel(&out, 90, 70), [255, 255, 255, 255], "the capture sits in the middle");
        let (_, from, to) = BACKDROPS[2];
        assert!(close(pixel(&out, 1, 1), from), "top-left starts the gradient: {:?}", pixel(&out, 1, 1));
        assert!(close(pixel(&out, 178, 138), to), "bottom-right ends it: {:?}", pixel(&out, 178, 138));
        assert!(pixel(&out, 41, 41)[2] < 250, "the capture's corner is rounded away: {:?}", pixel(&out, 41, 41));
        let plain = export(&s, &[], None, Some(&Backdrop { shadow: false, ..b })).unwrap();
        let below = |shot: &Shot| pixel(shot, 90, 106).iter().take(3).map(|c| *c as u32).sum::<u32>();
        assert!(below(&out) < below(&plain), "the shadow darkens the gradient under the capture");
    }

    #[test]
    fn the_gradient_line_runs_corner_to_corner_on_a_square() {
        let (from, to) = gradient_line(BACKDROP_ANGLE, 100.0, 100.0);
        assert!(annot::dist(from, [0.0, 0.0]) < 0.01 && annot::dist(to, [100.0, 100.0]) < 0.01, "{from:?} {to:?}");
        assert_eq!(backdrop_stops(0).len(), 9);
        assert_eq!(backdrop_stops(0)[0].1, BACKDROPS[0].1);
        assert_eq!(backdrop_stops(0)[8].1, BACKDROPS[0].2);
    }

    #[test]
    fn text_is_measured_as_it_is_drawn() {
        let (w, h) = text_size("Hello", 20.0);
        assert!(w > 30.0 && w < 80.0, "{w}");
        assert_eq!(h, line_height(20.0));
        assert_eq!(text_size("a\nb", 20.0).1, 2.0 * line_height(20.0));
        assert!(text_size("Hello world", 20.0).0 > w);
    }

    #[test]
    fn counter_numerals_contrast_with_the_badge() {
        assert_eq!(counter_ink([255, 255, 255]), 0.0);
        assert_eq!(counter_ink([255, 204, 0]), 0.0);
        assert_eq!(counter_ink([0, 0, 0]), 1.0);
        assert_eq!(counter_ink([255, 59, 48]), 1.0);
    }
}
