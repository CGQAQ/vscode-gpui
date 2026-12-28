//! The colors of pictures. A photo or a screenshot often has a profile that
//! tells what its numbers mean. They are changed into those of the screen.
use image::{RgbaImage, codecs::png::PngEncoder};
use moxcms::{ColorProfile, DataColorSpace, Layout, Transform8BitExecutor, TransformOptions};
use std::sync::Arc;

/// What changes the numbers of a picture, if they have to change at all.
#[derive(Default)]
pub struct Colors {
    change: Option<(Arc<Transform8BitExecutor>, Layout)>,
    /// What the numbers mean afterwards. Without one, they are sRGB.
    screen: Option<Arc<[u8]>>,
}

/// The profile of the screen, where the system shows all numbers as they are.
/// Tests get the same colors everywhere.
#[cfg(all(target_os = "macos", not(any(test, feature = "smoke"))))]
fn screen() -> Option<Vec<u8>> {
    super::system::screen().ok()
}
#[cfg(not(all(target_os = "macos", not(any(test, feature = "smoke")))))]
fn screen() -> Option<Vec<u8>> {
    None
}

impl Colors {
    /// `profile` is the one in the file. Pictures without one are sRGB.
    pub fn of(profile: Option<Vec<u8>>) -> Self {
        Self::between(profile, screen())
    }

    fn between(from: Option<Vec<u8>>, screen: Option<Vec<u8>>) -> Self {
        let read = |bytes: &[u8]| ColorProfile::new_from_slice(bytes).ok();
        let to = (screen.as_deref().and_then(read))
            .filter(|profile| profile.color_space == DataColorSpace::Rgb);
        let screen = to.is_some().then_some(screen).flatten();
        // The pixels of a CMYK picture are changed to RGB when it is read, so
        // its own profile does not fit them.
        let from = (from.as_deref().and_then(read)).filter(|profile| {
            matches!(
                profile.color_space,
                DataColorSpace::Rgb | DataColorSpace::Gray
            )
        });
        let mut colors = Self {
            change: None,
            screen: screen.map(Into::into),
        };
        if from.is_none() && to.is_none() {
            return colors;
        }
        let [from, to] = [from, to].map(|profile| profile.unwrap_or_else(ColorProfile::new_srgb));
        let layout = match from.color_space {
            DataColorSpace::Gray => Layout::GrayAlpha,
            _ => Layout::Rgba,
        };
        let change =
            from.create_transform_8bit(layout, &to, Layout::Rgba, TransformOptions::default());
        colors.change = change.ok().map(|change| (change, layout));
        // Many files have a profile that says sRGB. Their numbers stay exact.
        if colors.changes_nothing() {
            colors.change = None;
        }
        colors
    }

    fn changes_nothing(&self) -> bool {
        const STEP: u32 = 17;
        let gray = matches!(self.change, Some((_, Layout::GrayAlpha)));
        let colors = (0..16 * 16 * 16u32).map(|at| match gray {
            true => [at / 16; 3],
            false => [at / 256, at / 16 % 16, at % 16].map(|part| part * STEP),
        });
        let colors = colors.flat_map(|[r, g, b]| [r as u8, g as u8, b as u8, 255]);
        let before = RgbaImage::from_raw(64, 64, colors.collect()).unwrap();
        let mut after = before.clone();
        self.show(&mut after);
        (before.iter().zip(after.iter())).all(|(a, b)| a.abs_diff(*b) <= 1)
    }

    /// Change all pixels.
    pub fn show(&self, image: &mut RgbaImage) {
        let Some((change, layout)) = &self.change else {
            return;
        };
        let mut before = vec![];
        for pixels in image.chunks_mut(64 * 1024) {
            before.clear();
            match layout {
                Layout::GrayAlpha => before.extend(
                    (pixels.as_chunks::<4>().0.iter()).flat_map(|[gray, _, _, a]| [*gray, *a]),
                ),
                _ => before.extend_from_slice(pixels),
            }
            // It only fails if the lengths don't fit.
            let _ = change.transform(&before, pixels);
        }
    }

    /// What tells other programs what the numbers mean.
    pub fn profile(&self) -> Option<Arc<[u8]>> {
        self.screen.clone()
    }
}

/// A PNG file of a picture whose numbers mean what `profile` says.
pub fn png(image: &RgbaImage, profile: Option<&[u8]>) -> image::ImageResult<Vec<u8>> {
    use image::ImageEncoder;
    let mut png = vec![];
    let mut encoder = PngEncoder::new(&mut png);
    if let Some(profile) = profile {
        let _ = encoder.set_icc_profile(profile.to_vec());
    }
    let (width, height) = image.dimensions();
    encoder.write_image(image, width, height, image::ExtendedColorType::Rgba8)?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::prelude::v1::test;

    fn shown(colors: &Colors, pixel: [u8; 4]) -> [u8; 4] {
        // More than one part, and the last one is not full.
        let mut image = RgbaImage::from_pixel(150, 150, Rgba(pixel));
        colors.show(&mut image);
        assert!(image.pixels().all(|each| each == image.get_pixel(0, 0)));
        image.get_pixel(0, 0).0
    }

    fn near(a: [u8; 4], b: [u8; 4]) {
        let fits = a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(fits, "{a:?} is not {b:?}");
    }

    #[test]
    fn the_profile_of_a_picture_tells_what_its_colors_mean() {
        let p3 = || Some(ColorProfile::new_display_p3().encode().unwrap());
        let wide = Colors::between(p3(), None);
        near(shown(&wide, [234, 51, 35, 128]), [255, 0, 0, 128]);
        near(shown(&wide, [120, 120, 120, 255]), [120, 120, 120, 255]);
        assert!(wide.profile().is_none());
        // The other way round, for a screen with more colors.
        let screen = Colors::between(None, p3());
        near(shown(&screen, [255, 0, 0, 255]), [234, 51, 35, 255]);
        assert_eq!(screen.profile().as_deref(), p3().as_deref());
        // A screenshot that was made for this very screen stays as it is.
        let same = Colors::between(p3(), p3());
        assert!(same.change.is_none());
        assert_eq!(shown(&same, [234, 51, 35, 255]), [234, 51, 35, 255]);
    }

    #[test]
    fn gray_pictures_have_profiles_too() {
        let linear = ColorProfile::new_gray_with_gamma(1.).encode().unwrap();
        let colors = Colors::between(Some(linear), None);
        near(shown(&colors, [55, 55, 55, 7]), [128, 128, 128, 7]);
    }

    #[test]
    fn profiles_that_say_nothing_new_change_no_pixel() {
        let srgb = ColorProfile::new_srgb().encode().unwrap();
        for profile in [None, Some(srgb), Some(vec![]), Some(vec![7; 300])] {
            assert!(Colors::between(profile.clone(), None).change.is_none());
            let screen = Colors::between(None, profile.filter(|bytes| bytes.len() < 400));
            assert!(screen.change.is_none());
        }
    }
}
