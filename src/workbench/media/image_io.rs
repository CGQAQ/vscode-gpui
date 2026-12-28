//! AVIF pictures on macOS, where the system decodes them since version 13.
use super::decode::{Loaded, Trouble, check};
use image::RgbaImage;
use std::ffi::c_void;

type Object = *const c_void;

#[repr(C)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(allocator: Object, bytes: *const u8, length: isize) -> Object;
    fn CFRelease(object: Object);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceCreateWithData(data: Object, options: Object) -> Object;
    fn CGImageSourceCreateImageAtIndex(source: Object, index: usize, options: Object) -> Object;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: Object;
    fn CGColorSpaceCreateWithName(name: Object) -> Object;
    fn CGImageGetWidth(image: Object) -> usize;
    fn CGImageGetHeight(image: Object) -> usize;
    fn CGBitmapContextCreate(
        pixels: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        row: usize,
        colors: Object,
        layout: u32,
    ) -> Object;
    fn CGContextDrawImage(context: Object, area: Rect, image: Object);
}

/// Red, green, blue and alpha in this order, one byte for each. The colors are
/// darker by their transparency, as the system draws nothing else.
const RGBA: u32 = 1 | (4 << 12);

/// Something of the system that goes away when nobody needs it.
struct Owned(Object);

impl Owned {
    fn new(object: Object) -> Loaded<Self> {
        match object.is_null() {
            true => Err(Trouble::Broken),
            false => Ok(Self(object)),
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: The object is there, and this was its only owner.
        unsafe { CFRelease(self.0) }
    }
}

/// The color profile of the main screen. Windows show their numbers on it as
/// they are.
#[cfg(any(test, not(feature = "smoke")))]
pub fn screen() -> Loaded<Vec<u8>> {
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDataGetLength(data: Object) -> isize;
        fn CFDataGetBytePtr(data: Object) -> *const u8;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayCopyColorSpace(screen: u32) -> Object;
        fn CGColorSpaceCopyICCData(colors: Object) -> Object;
    }
    // SAFETY: Both objects belong to us and are only used if they are there.
    // The bytes are copied while the second one is alive.
    unsafe {
        let colors = Owned::new(CGDisplayCopyColorSpace(CGMainDisplayID()))?;
        let data = Owned::new(CGColorSpaceCopyICCData(colors.0))?;
        let (bytes, length) = (CFDataGetBytePtr(data.0), CFDataGetLength(data.0));
        match usize::try_from(length) {
            Ok(length) if length > 0 && !bytes.is_null() => {
                Ok(std::slice::from_raw_parts(bytes, length).to_vec())
            }
            _ => Err(Trouble::Broken),
        }
    }
}

pub fn decode(bytes: &[u8]) -> Loaded<RgbaImage> {
    let nothing = std::ptr::null();
    // SAFETY: The system copies the bytes. Each object lives longer than what
    // is made of it, and none is used if the system could not make it.
    let picture = unsafe {
        let data = Owned::new(CFDataCreate(nothing, bytes.as_ptr(), bytes.len() as isize))?;
        let source = Owned::new(CGImageSourceCreateWithData(data.0, nothing))?;
        Owned::new(CGImageSourceCreateImageAtIndex(source.0, 0, nothing))?
    };
    // SAFETY: The picture is alive.
    let size = unsafe { (CGImageGetWidth(picture.0), CGImageGetHeight(picture.0)) };
    let side = |side: usize| u32::try_from(side).map_err(|_| Trouble::Large(None));
    let (width, height) = (side(size.0)?, side(size.1)?);
    check((width, height))?;
    let mut pixels = vec![0; size.0 * size.1 * 4];
    let area = Rect {
        x: 0.,
        y: 0.,
        width: size.0 as f64,
        height: size.1 as f64,
    };
    // SAFETY: The pixels have room for all rows and outlive the context.
    unsafe {
        let colors = Owned::new(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
        let context = Owned::new(CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            size.0,
            size.1,
            8,
            size.0 * 4,
            colors.0,
            RGBA,
        ))?;
        CGContextDrawImage(context.0, area, picture.0);
    }
    pixels.chunks_exact_mut(4).for_each(lighten);
    RgbaImage::from_raw(width, height, pixels).ok_or(Trouble::Broken)
}

/// Gives a color back what its transparency took.
fn lighten(pixel: &mut [u8]) {
    let alpha = u32::from(pixel[3]);
    if alpha != 0 && alpha != 255 {
        for color in &mut pixel[..3] {
            *color = ((u32::from(*color) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_of_the_screen_can_be_read() {
        // A computer without a screen has none.
        if let Ok(profile) = screen() {
            assert!(moxcms::ColorProfile::new_from_slice(&profile).is_ok());
        }
    }

    #[test]
    fn avif_pictures_keep_their_colors_and_transparency() {
        let sample = super::super::decode::avif();
        // macOS 12 has no decoder.
        if let Ok(picture) = decode(&sample) {
            assert_eq!(picture.dimensions(), (64, 48));
            let [r, g, b, a] = picture.get_pixel(8, 8).0;
            assert!(
                r.abs_diff(220) < 12 && g.abs_diff(40) < 24 && b.abs_diff(40) < 12 && a == 255,
                "{r} {g} {b} {a}"
            );
            assert_eq!(picture.get_pixel(50, 8)[3], 0);
        }
        assert!(decode(b"no picture").is_err());
        let mut half = [100, 50, 0, 128];
        lighten(&mut half);
        assert_eq!(half, [199, 100, 0, 128]);
    }
}
