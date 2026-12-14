//! Images in and out of a `Shot`: decoding and encoding with ImageIO, and reading a
//! screenshot's pixels.

use std::ffi::c_void;

use super::ffi::*;
use crate::capture::shot::{Format, Shot};

/// `kCGImageAlphaPremultipliedLast`: RGBA byte order, premultiplied.
const ALPHA_PREMULTIPLIED_LAST: u32 = 1;
/// `kCGImageAlphaNone`, `kCGImageAlphaNoneSkipLast` and `kCGImageAlphaNoneSkipFirst`: an image
/// that says it has no transparency.
const ALPHA_NONE: [u32; 3] = [0, 5, 6];
const ALPHA_NONE_SKIP_LAST: u32 = 5;
/// `kCGBlendModeCopy`: the source replaces the destination, with no compositing to do.
const BLEND_COPY: i32 = 17;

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
pub fn encode_image(shot: &Shot, format: Format) -> Result<Vec<u8>, String> {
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
            let opaque = format == Format::Jpeg;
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
pub(super) unsafe fn rgba_from_capture(image: *const c_void, scale: f32) -> Result<Shot, String> {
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
        crate::diag::trace::mark("  screenshot in sRGB pixels");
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
        crate::diag::trace::mark("  screenshot in sRGB pixels");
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
}
