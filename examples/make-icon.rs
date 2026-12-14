//! Draws Glimp's app icon with CoreGraphics and writes an `.iconset` folder of PNGs, every size
//! drawn from vectors rather than scaled down. `scripts/make-icon.sh` turns it into
//! `assets/AppIcon.icns`.
//!
//! The design: off-white paper and four near-black viewfinder corners, the same mark as the
//! menu bar icon. Flat on purpose: macOS 26 and later add the Liquid Glass light, edge and
//! depth themselves, and artwork with its own highlights or shadows fights them (HIG › App
//! icons).
//!
//! Two forms of the same icon:
//! - The `.icns` bitmap on the legacy macOS 11–15 grid (an 824-point rounded square with a drop
//!   shadow). macOS 14 and 15 show it as drawn; macOS 26 and later recognise the shape and
//!   re-mask it to their own, so it serves every version without a compiled asset catalog.
//! - The Icon Composer source `assets/AppIcon.icon`: a full-bleed background (the gradient in its
//!   `icon.json`) and the mark as one SVG layer, which this writes. The system applies the shape
//!   and builds the dark, clear and tinted appearances from it.
//!
//! It also draws the menu bar icon: the same corners, as a black
//! template image on an 18-point grid at 1× and 2×, with strokes matched to the system's own
//! menu bar symbols. macOS tints a template image for light and dark menu bars.
//!
//! `cargo run --example make-icon -- <out.iconset> [<assets folder>]`

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::Path;

type Ctx = *mut c_void;
type MPath = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    w: f64,
    h: f64,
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
    fn CGContextAddPath(ctx: Ctx, path: *const c_void);
    fn CGContextClip(ctx: Ctx);
    fn CGContextFillPath(ctx: Ctx);
    fn CGContextStrokePath(ctx: Ctx);
    fn CGContextSetRGBFillColor(ctx: Ctx, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetRGBStrokeColor(ctx: Ctx, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetLineWidth(ctx: Ctx, w: f64);
    fn CGContextSetLineCap(ctx: Ctx, cap: i32);
    fn CGContextSetLineJoin(ctx: Ctx, join: i32);
    fn CGContextSetShadowWithColor(ctx: Ctx, offset: Size, blur: f64, color: *const c_void);
    fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> *const c_void;
    fn CGColorRelease(color: *const c_void);
    fn CGGradientCreateWithColorComponents(space: *mut c_void, components: *const f64, locations: *const f64, count: usize) -> *const c_void;
    fn CGGradientRelease(gradient: *const c_void);
    fn CGContextDrawLinearGradient(ctx: Ctx, gradient: *const c_void, start: Point, end: Point, options: u32);
    fn CGPathCreateMutable() -> MPath;
    fn CGPathRelease(path: MPath);
    fn CGPathMoveToPoint(path: MPath, m: *const c_void, x: f64, y: f64);
    fn CGPathAddLineToPoint(path: MPath, m: *const c_void, x: f64, y: f64);
    fn CGPathAddArcToPoint(path: MPath, m: *const c_void, x1: f64, y1: f64, x2: f64, y2: f64, r: f64);
    fn CGPathCloseSubpath(path: MPath);
    static kCGColorSpaceSRGB: *const c_void;
}

const PREMULTIPLIED_LAST: u32 = 1;
const ROUND: i32 = 1;

/// The palette, never pure white or black: off-white paper and Apple's near-black ink (#1D1D1F).
const PAPER_TOP: [f64; 3] = [0xFA as f64 / 255.0, 0xFA as f64 / 255.0, 0xF9 as f64 / 255.0];
const PAPER_BOTTOM: [f64; 3] = [0xE4 as f64 / 255.0, 0xE5 as f64 / 255.0, 0xEA as f64 / 255.0];
const INK: [f64; 3] = [0x1D as f64 / 255.0, 0x1D as f64 / 255.0, 0x1F as f64 / 255.0];

/// The corners' stroke, in points on the menu bar icon's 18-point grid; the app icon scales it
/// with everything else, so the two marks match.
const MARK_WEIGHT: f64 = 1.75;
/// The mark's arm length and elbow radius on the same grid, for a 13-point span.
const MARK_ARM: f64 = 4.5;
const MARK_ELBOW: f64 = 1.875;
const MARK_SPAN: f64 = 13.0;
/// How much of the icon's shape the mark spans, edge to edge of its centre lines.
const MARK_SHARE: f64 = 0.6;

/// The legacy macOS 11–15 grid: an 824-point body, centred on the 1024 canvas, with a drop
/// shadow below it. macOS 26 and later still accept a `.icns` drawn on it: they recognise the
/// rounded square, re-mask it to their own shape and add the Liquid Glass edge themselves.
const BODY: f64 = 824.0;
const INSET: f64 = (1024.0 - BODY) / 2.0;

/// The icon body: a superellipse, the smooth "squircle" macOS icons use.
fn squircle() -> MPath {
    let (c, r, n) = (512.0, BODY / 2.0, 5.0_f64);
    // SAFETY: a fresh mutable path, filled with points and closed.
    unsafe {
        let path = CGPathCreateMutable();
        for i in 0..=720 {
            let t = i as f64 / 720.0 * std::f64::consts::TAU;
            let (ct, st) = (t.cos(), t.sin());
            let x = c + r * ct.signum() * ct.abs().powf(2.0 / n);
            let y = c + r * st.signum() * st.abs().powf(2.0 / n);
            if i == 0 { CGPathMoveToPoint(path, std::ptr::null(), x, y) } else { CGPathAddLineToPoint(path, std::ptr::null(), x, y) }
        }
        CGPathCloseSubpath(path);
        path
    }
}

/// Fills the current clip with a gradient through `stops` (`(at, [r, g, b, a])`).
unsafe fn gradient(ctx: Ctx, space: *mut c_void, stops: &[(f64, [f64; 4])], from: Point, to: Point) {
    let comps: Vec<f64> = stops.iter().flat_map(|(_, c)| *c).collect();
    let locs: Vec<f64> = stops.iter().map(|(t, _)| *t).collect();
    // SAFETY: the caller passes a valid context and colour space; the gradient is released.
    unsafe {
        let g = CGGradientCreateWithColorComponents(space, comps.as_ptr(), locs.as_ptr(), stops.len());
        CGContextDrawLinearGradient(ctx, g, from, to, 3);
        CGGradientRelease(g);
    }
}

/// One viewfinder corner: two arms meeting in a rounded elbow at `(x, y)`, reaching `arm`
/// along `dx` and `dy` (each ±1).
unsafe fn corner(path: MPath, x: f64, y: f64, dx: f64, dy: f64, arm: f64, elbow: f64) {
    // SAFETY: the caller passes a valid mutable path.
    unsafe {
        CGPathMoveToPoint(path, std::ptr::null(), x + dx * arm, y);
        CGPathAddArcToPoint(path, std::ptr::null(), x, y, x, y + dy * arm, elbow);
        CGPathAddLineToPoint(path, std::ptr::null(), x, y + dy * arm);
    }
}

/// The mark's geometry in 1024-unit canvas space for an icon shape `size` wide, centred (the
/// 824 body of the legacy grid, or the whole 1024 canvas of an Icon Composer layer):
/// `(lo, hi, arm, elbow, width)`.
fn mark(size: f64) -> (f64, f64, f64, f64, f64) {
    let span = size * MARK_SHARE;
    let unit = span / MARK_SPAN;
    (512.0 - span / 2.0, 512.0 + span / 2.0, MARK_ARM * unit, MARK_ELBOW * unit, MARK_WEIGHT * unit)
}

/// The icon drawn into `px` × `px` straight-alpha RGBA.
fn draw(px: usize) -> Vec<u8> {
    let mut buf = vec![0u8; px * px * 4];
    // SAFETY: the context draws into `buf`, which outlives it; every Create is released.
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(buf.as_mut_ptr().cast(), px, px, 8, px * 4, space, PREMULTIPLIED_LAST);
        assert!(!ctx.is_null(), "a bitmap context");
        // Draw in 1024-unit icon space with a top-left origin.
        let k = px as f64 / 1024.0;
        CGContextTranslateCTM(ctx, 0.0, px as f64);
        CGContextScaleCTM(ctx, k, -k);

        let body = squircle();

        // The legacy grid's shadow under the body, which macOS 14 and 15 expect to be drawn
        // into the artwork (offsets ignore the flip: negative is down).
        let shadow = CGColorCreateSRGB(0.0, 0.0, 0.0, 0.28);
        CGContextSaveGState(ctx);
        CGContextSetShadowWithColor(ctx, Size { w: 0.0, h: -12.0 * k }, 28.0 * k, shadow);
        CGContextSetRGBFillColor(ctx, PAPER_TOP[0], PAPER_TOP[1], PAPER_TOP[2], 1.0);
        CGContextAddPath(ctx, body);
        CGContextFillPath(ctx);
        CGContextRestoreGState(ctx);
        CGColorRelease(shadow);

        // The body: off-white, a touch warmer at the top and cooler at the bottom. A plain
        // gradient only: macOS 26 and later add the light, the glass edge and the depth, and
        // artwork that bakes its own in fights them (HIG › App icons).
        CGContextSaveGState(ctx);
        CGContextAddPath(ctx, body);
        CGContextClip(ctx);
        gradient(
            ctx,
            space,
            &[(0.0, [PAPER_TOP[0], PAPER_TOP[1], PAPER_TOP[2], 1.0]), (1.0, [PAPER_BOTTOM[0], PAPER_BOTTOM[1], PAPER_BOTTOM[2], 1.0])],
            Point { x: 512.0, y: INSET },
            Point { x: 512.0, y: INSET + BODY },
        );
        CGContextRestoreGState(ctx);

        // A faint edge, so the light body holds its shape on a light background on macOS 14
        // and 15, which draw no edge of their own.
        CGContextSaveGState(ctx);
        CGContextAddPath(ctx, body);
        CGContextClip(ctx);
        CGContextAddPath(ctx, body);
        CGContextSetRGBStrokeColor(ctx, INK[0], INK[1], INK[2], 0.10);
        CGContextSetLineWidth(ctx, 4.0);
        CGContextStrokePath(ctx);
        CGContextRestoreGState(ctx);

        // The mark: the menu bar icon's four corners, in the same proportions, flat near-black.
        let frame = CGPathCreateMutable();
        let (lo, hi, arm, elbow, width) = mark(BODY);
        corner(frame, lo, lo, 1.0, 1.0, arm, elbow);
        corner(frame, hi, lo, -1.0, 1.0, arm, elbow);
        corner(frame, hi, hi, -1.0, -1.0, arm, elbow);
        corner(frame, lo, hi, 1.0, -1.0, arm, elbow);
        CGContextSetRGBStrokeColor(ctx, INK[0], INK[1], INK[2], 1.0);
        CGContextSetLineWidth(ctx, width);
        CGContextSetLineCap(ctx, ROUND);
        CGContextSetLineJoin(ctx, ROUND);
        CGContextAddPath(ctx, frame);
        CGContextStrokePath(ctx);
        CGPathRelease(frame);

        CGPathRelease(body);
        CGContextRelease(ctx);
        CGColorSpaceRelease(space);
    }
    // Premultiplied to straight alpha for PNG.
    for p in buf.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    buf
}

/// The mark as an SVG layer for Icon Composer, on its 1024 canvas: the four corners as filled
/// outlines (round caps and elbows), since a layer should be plain filled shapes. Icon Composer
/// recolours it per appearance, so the fill colour here is only the default.
fn mark_svg() -> String {
    let (lo, hi, arm, e, w) = mark(1024.0);
    let h = w / 2.0;
    // One top-left corner at the origin; the others are mirrors of it.
    let d = format!(
        "M{arm:.2} {mh:.2}H{e:.2}A{ro:.2} {ro:.2} 0 0 0 {mh:.2} {e:.2}V{arm:.2}A{h:.2} {h:.2} 0 0 0 {h:.2} {arm:.2}V{e:.2}A{ri:.2} {ri:.2} 0 0 1 {e:.2} {h:.2}H{arm:.2}A{h:.2} {h:.2} 0 0 0 {arm:.2} {mh:.2}Z",
        mh = -h,
        ro = e + h,
        ri = e - h,
    );
    let mut out = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">"#);
    out.push('\n');
    let ink = format!("#{:02X}{:02X}{:02X}", (INK[0] * 255.0).round() as u8, (INK[1] * 255.0).round() as u8, (INK[2] * 255.0).round() as u8);
    for (x, y, sx, sy) in [(lo, lo, 1, 1), (hi, lo, -1, 1), (hi, hi, -1, -1), (lo, hi, 1, -1)] {
        out.push_str(&format!(r#"  <path fill="{ink}" transform="translate({x:.2} {y:.2}) scale({sx} {sy})" d="{d}"/>"#));
        out.push('\n');
    }
    out.push_str("</svg>\n");
    out
}

/// The menu bar icon drawn into `px` × `px` RGBA: black with alpha, on an 18-unit grid.
fn draw_menubar(px: usize) -> Vec<u8> {
    let mut buf = vec![0u8; px * px * 4];
    // SAFETY: the context draws into `buf`, which outlives it; every Create is released.
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(buf.as_mut_ptr().cast(), px, px, 8, px * 4, space, PREMULTIPLIED_LAST);
        assert!(!ctx.is_null(), "a bitmap context");
        let k = px as f64 / 18.0;
        CGContextTranslateCTM(ctx, 0.0, px as f64);
        CGContextScaleCTM(ctx, k, -k);

        // Viewfinder corners on the 18-point grid, `MARK_WEIGHT` strokes to sit with the weight
        // of the other menu bar icons.
        let hinted = px <= 18;
        // At 1× the stroke rounds to 2 whole pixels; from 2× up it's drawn at its true weight.
        let (lo, hi, arm, elbow, width) = if hinted { (3.0, 15.0, 4.0, 1.5, 2.0) } else { (2.5, 15.5, 4.5, 1.875, MARK_WEIGHT) };
        let frame = CGPathCreateMutable();
        corner(frame, lo, lo, 1.0, 1.0, arm, elbow);
        corner(frame, hi, lo, -1.0, 1.0, arm, elbow);
        corner(frame, hi, hi, -1.0, -1.0, arm, elbow);
        corner(frame, lo, hi, 1.0, -1.0, arm, elbow);
        CGContextSetRGBStrokeColor(ctx, 0.0, 0.0, 0.0, 1.0);
        CGContextSetLineWidth(ctx, width);
        CGContextSetLineCap(ctx, ROUND);
        CGContextSetLineJoin(ctx, ROUND);
        CGContextAddPath(ctx, frame);
        CGContextStrokePath(ctx);
        CGPathRelease(frame);

        CGContextRelease(ctx);
        CGColorSpaceRelease(space);
    }
    // Black throughout, so straight alpha is just the coverage with the colour left at zero.
    for p in buf.chunks_exact_mut(4) {
        p[0] = 0;
        p[1] = 0;
        p[2] = 0;
    }
    buf
}

fn write_png(path: &Path, px: usize, rgba: &[u8], dpi: u32) {
    let file = std::fs::File::create(path).expect("writable iconset");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), px as u32, px as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let ppm = (dpi as f64 / 0.0254).round() as u32;
    enc.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
    enc.write_header().and_then(|mut w| w.write_image_data(rgba)).expect("PNG written");
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "AppIcon.iconset".into());
    let dir = Path::new(&out);
    std::fs::create_dir_all(dir).expect("an iconset folder");
    // The sizes `iconutil` expects: each point size at 1× and 2×.
    for pt in [16usize, 32, 128, 256, 512] {
        write_png(&dir.join(format!("icon_{pt}x{pt}.png")), pt, &draw(pt), 72);
        write_png(&dir.join(format!("icon_{pt}x{pt}@2x.png")), pt * 2, &draw(pt * 2), 144);
    }
    println!("wrote {}", dir.display());
    if let Some(assets) = std::env::args().nth(2) {
        let dir = Path::new(&assets);
        std::fs::create_dir_all(dir).expect("an assets folder");
        write_png(&dir.join("MenuBarIcon.png"), 18, &draw_menubar(18), 72);
        write_png(&dir.join("MenuBarIcon@2x.png"), 36, &draw_menubar(36), 144);
        println!("wrote the menu bar icon to {}", dir.display());
        // The Icon Composer source's one vector layer; its background is the fill in icon.json.
        let layers = dir.join("AppIcon.icon").join("Assets");
        std::fs::create_dir_all(&layers).expect("an Icon Composer folder");
        std::fs::write(layers.join("mark.svg"), mark_svg()).expect("the mark layer written");
        println!("wrote the Icon Composer layer to {}", layers.display());
    }
}
