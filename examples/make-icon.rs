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
    fn CGBitmapContextCreate(
        data: *mut c_void,
        w: usize,
        h: usize,
        bpc: usize,
        bpr: usize,
        space: *mut c_void,
        info: u32,
    ) -> Ctx;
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
    fn CGGradientCreateWithColorComponents(
        space: *mut c_void,
        components: *const f64,
        locations: *const f64,
        count: usize,
    ) -> *const c_void;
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

const PAPER_TOP: [f64; 3] = [0xFA as f64 / 255.0, 0xFA as f64 / 255.0, 0xF9 as f64 / 255.0];
const PAPER_BOTTOM: [f64; 3] = [0xE4 as f64 / 255.0, 0xE5 as f64 / 255.0, 0xEA as f64 / 255.0];
const INK: [f64; 3] = [0x1D as f64 / 255.0, 0x1D as f64 / 255.0, 0x1F as f64 / 255.0];

const MARK_WEIGHT: f64 = 1.75;
const MARK_ARM: f64 = 4.5;
const MARK_ELBOW: f64 = 1.875;
const MARK_SPAN: f64 = 13.0;
const MARK_SHARE: f64 = 0.6;

const BODY: f64 = 824.0;
const INSET: f64 = (1024.0 - BODY) / 2.0;

fn squircle() -> MPath {
    let (c, r, n) = (512.0, BODY / 2.0, 5.0_f64);
    unsafe {
        let path = CGPathCreateMutable();
        for i in 0..=720 {
            let t = i as f64 / 720.0 * std::f64::consts::TAU;
            let (ct, st) = (t.cos(), t.sin());
            let x = c + r * ct.signum() * ct.abs().powf(2.0 / n);
            let y = c + r * st.signum() * st.abs().powf(2.0 / n);
            if i == 0 {
                CGPathMoveToPoint(path, std::ptr::null(), x, y)
            } else {
                CGPathAddLineToPoint(path, std::ptr::null(), x, y)
            }
        }
        CGPathCloseSubpath(path);
        path
    }
}

unsafe fn gradient(ctx: Ctx, space: *mut c_void, stops: &[(f64, [f64; 4])], from: Point, to: Point) {
    let comps: Vec<f64> = stops.iter().flat_map(|(_, c)| *c).collect();
    let locs: Vec<f64> = stops.iter().map(|(t, _)| *t).collect();
    unsafe {
        let g = CGGradientCreateWithColorComponents(space, comps.as_ptr(), locs.as_ptr(), stops.len());
        CGContextDrawLinearGradient(ctx, g, from, to, 3);
        CGGradientRelease(g);
    }
}

unsafe fn corner(path: MPath, x: f64, y: f64, dx: f64, dy: f64, arm: f64, elbow: f64) {
    unsafe {
        CGPathMoveToPoint(path, std::ptr::null(), x + dx * arm, y);
        CGPathAddArcToPoint(path, std::ptr::null(), x, y, x, y + dy * arm, elbow);
        CGPathAddLineToPoint(path, std::ptr::null(), x, y + dy * arm);
    }
}

fn mark(size: f64) -> (f64, f64, f64, f64, f64) {
    let span = size * MARK_SHARE;
    let unit = span / MARK_SPAN;
    (
        512.0 - span / 2.0,
        512.0 + span / 2.0,
        MARK_ARM * unit,
        MARK_ELBOW * unit,
        MARK_WEIGHT * unit,
    )
}

fn draw(px: usize) -> Vec<u8> {
    let mut buf = vec![0u8; px * px * 4];
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(buf.as_mut_ptr().cast(), px, px, 8, px * 4, space, PREMULTIPLIED_LAST);
        assert!(!ctx.is_null(), "a bitmap context");
        let k = px as f64 / 1024.0;
        CGContextTranslateCTM(ctx, 0.0, px as f64);
        CGContextScaleCTM(ctx, k, -k);

        let body = squircle();

        let shadow = CGColorCreateSRGB(0.0, 0.0, 0.0, 0.28);
        CGContextSaveGState(ctx);
        CGContextSetShadowWithColor(ctx, Size { w: 0.0, h: -12.0 * k }, 28.0 * k, shadow);
        CGContextSetRGBFillColor(ctx, PAPER_TOP[0], PAPER_TOP[1], PAPER_TOP[2], 1.0);
        CGContextAddPath(ctx, body);
        CGContextFillPath(ctx);
        CGContextRestoreGState(ctx);
        CGColorRelease(shadow);

        CGContextSaveGState(ctx);
        CGContextAddPath(ctx, body);
        CGContextClip(ctx);
        gradient(
            ctx,
            space,
            &[
                (0.0, [PAPER_TOP[0], PAPER_TOP[1], PAPER_TOP[2], 1.0]),
                (1.0, [PAPER_BOTTOM[0], PAPER_BOTTOM[1], PAPER_BOTTOM[2], 1.0]),
            ],
            Point { x: 512.0, y: INSET },
            Point {
                x: 512.0,
                y: INSET + BODY,
            },
        );
        CGContextRestoreGState(ctx);

        CGContextSaveGState(ctx);
        CGContextAddPath(ctx, body);
        CGContextClip(ctx);
        CGContextAddPath(ctx, body);
        CGContextSetRGBStrokeColor(ctx, INK[0], INK[1], INK[2], 0.10);
        CGContextSetLineWidth(ctx, 4.0);
        CGContextStrokePath(ctx);
        CGContextRestoreGState(ctx);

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
    for p in buf.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    buf
}

fn mark_svg() -> String {
    let (lo, hi, arm, e, w) = mark(1024.0);
    let h = w / 2.0;
    let d = format!(
        "M{arm:.2} {mh:.2}H{e:.2}A{ro:.2} {ro:.2} 0 0 0 {mh:.2} {e:.2}V{arm:.2}A{h:.2} {h:.2} 0 0 0 {h:.2} {arm:.2}V{e:.2}A{ri:.2} {ri:.2} 0 0 1 {e:.2} {h:.2}H{arm:.2}A{h:.2} {h:.2} 0 0 0 {arm:.2} {mh:.2}Z",
        mh = -h,
        ro = e + h,
        ri = e - h,
    );
    let mut out =
        String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">"#);
    out.push('\n');
    let ink = format!(
        "#{:02X}{:02X}{:02X}",
        (INK[0] * 255.0).round() as u8,
        (INK[1] * 255.0).round() as u8,
        (INK[2] * 255.0).round() as u8
    );
    for (x, y, sx, sy) in [(lo, lo, 1, 1), (hi, lo, -1, 1), (hi, hi, -1, -1), (lo, hi, 1, -1)] {
        out.push_str(&format!(
            r#"  <path fill="{ink}" transform="translate({x:.2} {y:.2}) scale({sx} {sy})" d="{d}"/>"#
        ));
        out.push('\n');
    }
    out.push_str("</svg>\n");
    out
}

fn draw_menubar(px: usize) -> Vec<u8> {
    let mut buf = vec![0u8; px * px * 4];
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(buf.as_mut_ptr().cast(), px, px, 8, px * 4, space, PREMULTIPLIED_LAST);
        assert!(!ctx.is_null(), "a bitmap context");
        let k = px as f64 / 18.0;
        CGContextTranslateCTM(ctx, 0.0, px as f64);
        CGContextScaleCTM(ctx, k, -k);

        let hinted = px <= 18;
        let (lo, hi, arm, elbow, width) = if hinted {
            (3.0, 15.0, 4.0, 1.5, 2.0)
        } else {
            (2.5, 15.5, 4.5, 1.875, MARK_WEIGHT)
        };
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
    for p in buf.as_chunks_mut::<4>().0 {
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
    enc.set_pixel_dims(Some(png::PixelDimensions {
        xppu: ppm,
        yppu: ppm,
        unit: png::Unit::Meter,
    }));
    enc.write_header()
        .and_then(|mut w| w.write_image_data(rgba))
        .expect("PNG written");
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "AppIcon.iconset".into());
    let dir = Path::new(&out);
    std::fs::create_dir_all(dir).expect("an iconset folder");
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
        let layers = dir.join("AppIcon.icon").join("Assets");
        std::fs::create_dir_all(&layers).expect("an Icon Composer folder");
        std::fs::write(layers.join("mark.svg"), mark_svg()).expect("the mark layer written");
        println!("wrote the Icon Composer layer to {}", layers.display());
    }
}
