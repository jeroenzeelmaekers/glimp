//! Text as the export sets it: one line of the bold system font, measured and drawn with
//! CoreText. The annotation model measures with this and the export draws with it, so a text
//! mark's box on screen is the box it has in the saved image.

#![allow(unsafe_code)]

use std::ffi::c_void;

pub(super) type Ctx = *mut c_void;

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
    fn CGContextSetTextMatrix(ctx: Ctx, t: CGAffineTransform);
    fn CGContextSetTextPosition(ctx: Ctx, x: f64, y: f64);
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

const UTF8: u32 = 0x0800_0100;
/// `kCTFontUIFontEmphasizedSystem`: the bold system font.
const UI_FONT_EMPHASIZED: u32 = 3;

/// One line of bold system text, ready to measure and draw.
pub(super) struct Line {
    line: *const c_void,
    font: *const c_void,
}

impl Line {
    pub(super) fn new(text: &str, size: f32) -> Option<Line> {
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

    pub(super) fn width(&self) -> f64 {
        // SAFETY: the line is valid; null out-pointers are allowed.
        unsafe { CTLineGetTypographicBounds(self.line, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }
    }

    pub(super) fn ascent(&self) -> f64 {
        // SAFETY: the font is valid.
        unsafe { CTFontGetAscent(self.font) }
    }

    pub(super) fn descent(&self) -> f64 {
        // SAFETY: the font is valid.
        unsafe { CTFontGetDescent(self.font) }
    }

    /// Draws with the baseline starting at `(x, y)` in the flipped (top-left origin) space.
    pub(super) fn draw(&self, ctx: Ctx, x: f64, y: f64) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_measured_as_it_is_drawn() {
        let (w, h) = text_size("Hello", 20.0);
        assert!(w > 30.0 && w < 80.0, "{w}");
        assert_eq!(h, line_height(20.0));
        assert_eq!(text_size("a\nb", 20.0).1, 2.0 * line_height(20.0));
        assert!(text_size("Hello world", 20.0).0 > w);
    }
}
