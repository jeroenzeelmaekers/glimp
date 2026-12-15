use std::ffi::c_void;

use super::ffi::*;
use crate::capture::shot::{Format, Shot};

const ALPHA_PREMULTIPLIED_LAST: u32 = 1;
const ALPHA_NONE: [u32; 3] = [0, 5, 6];
const ALPHA_NONE_SKIP_LAST: u32 = 5;
const BLEND_COPY: i32 = 17;

pub fn decode_image(bytes: &[u8]) -> Result<Shot, String> {
    unsafe {
        let data =
            CFDataCreateWithBytesNoCopy(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, kCFAllocatorNull);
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

const LOSSY_QUALITY: f64 = 0.9;

pub(super) fn opaque_image(
    shot: &Shot,
) -> Result<objc2_core_foundation::CFRetained<objc2_core_graphics::CGImage>, String> {
    let (w, h) = (shot.width as usize, shot.height as usize);
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let provider = CGDataProviderCreateWithData(
            std::ptr::null_mut(),
            shot.rgba.as_ptr().cast(),
            shot.rgba.len(),
            std::ptr::null(),
        );
        let image = CGImageCreate(
            w,
            h,
            8,
            32,
            w * 4,
            space,
            ALPHA_NONE_SKIP_LAST,
            provider,
            std::ptr::null(),
            false,
            0,
        );
        CGDataProviderRelease(provider);
        CGColorSpaceRelease(space);
        std::ptr::NonNull::new(image.cast_mut().cast::<objc2_core_graphics::CGImage>())
            .map(|image| objc2_core_foundation::CFRetained::from_raw(image))
            .ok_or_else(|| "could not make an image to read".to_string())
    }
}

pub fn encode_image(shot: &Shot, format: Format) -> Result<Vec<u8>, String> {
    let (w, h) = (shot.width as usize, shot.height as usize);
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let mut buf = Vec::new();
        let image = if shot.opaque {
            let provider = CGDataProviderCreateWithData(
                std::ptr::null_mut(),
                shot.rgba.as_ptr().cast(),
                shot.rgba.len(),
                std::ptr::null(),
            );
            let image = CGImageCreate(
                w,
                h,
                8,
                32,
                w * 4,
                space,
                ALPHA_NONE_SKIP_LAST,
                provider,
                std::ptr::null(),
                false,
                0,
            );
            CGDataProviderRelease(provider);
            image
        } else {
            let opaque = format == Format::Jpeg;
            buf = shot.rgba.to_vec();
            for px in buf.as_chunks_mut::<4>().0 {
                let a = px[3] as u32;
                if a != 255 {
                    for c in &mut px[..3] {
                        *c = if opaque {
                            ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8
                        } else {
                            ((*c as u32 * a + 127) / 255) as u8
                        };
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
        let keys = [
            kCGImageDestinationLossyCompressionQuality,
            kCGImagePropertyDPIWidth,
            kCGImagePropertyDPIHeight,
        ];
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
        let out = if ok {
            Ok(std::slice::from_raw_parts(CFDataGetBytePtr(data), CFDataGetLength(data) as usize).to_vec())
        } else {
            Err(format!("couldn't encode {}", format.label()))
        };
        CFRelease(data);
        drop(buf);
        out
    }
}

const BYTE_ORDER_MASK: u32 = 0x7000;
const BYTE_ORDER_32_LITTLE: u32 = 0x2000;
const ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
const ALPHA_NONE_SKIP_FIRST: u32 = 6;

pub(super) unsafe fn rgba_from_capture(image: *const c_void, scale: f32) -> Result<Shot, String> {
    unsafe {
        let (w, h, stride) = (
            CGImageGetWidth(image),
            CGImageGetHeight(image),
            CGImageGetBytesPerRow(image),
        );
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
            for (o, i) in out.as_chunks_mut::<4>().0.iter_mut().zip(line.as_chunks::<4>().0) {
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

unsafe fn rgba_from_image(image: *const c_void, scale: f32) -> Result<Shot, String> {
    unsafe {
        let (w, h) = (CGImageGetWidth(image), CGImageGetHeight(image));
        if w == 0 || h == 0 {
            return Err("the screenshot was empty".into());
        }
        let opaque = ALPHA_NONE.contains(&CGImageGetAlphaInfo(image));
        let mut buf = Shot::buffer(w * h * 4);
        let pixels = Shot::pixels_mut(&mut buf);
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            space,
            ALPHA_PREMULTIPLIED_LAST,
        );
        CGColorSpaceRelease(space);
        if ctx.is_null() {
            return Err("could not allocate a bitmap for the screenshot".into());
        }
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

pub fn unpremultiply(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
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
        let off = shot
            .rgba
            .iter()
            .zip(back.rgba.iter())
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max()
            .unwrap();
        assert!(off <= 2, "sRGB in, sRGB out: the worst channel is off by {off}");
    }

    #[test]
    fn decode_rejects_junk() {
        assert!(decode_image(b"definitely not an image").is_err());
    }
}
