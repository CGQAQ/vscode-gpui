//! Pictures of extensions, in the gutter and between letters.
use super::*;
use base64::prelude::*;
use gpui::{Asset, Image, ImageFormat, RenderImage};

/// Larger ones are for something else.
const MOST_BYTES: u64 = 4 << 20;
const MOST_SIDE: u32 = 4096;
/// GPUI draws an SVG larger than it is, to scale it down.
const SMOOTH: f32 = gpui::SMOOTH_SVG_SCALE_FACTOR;

/// A picture, and how large it is without any style.
#[derive(Clone, Debug)]
pub(in crate::workbench) struct Picture {
    pub image: Arc<RenderImage>,
    pub size: Size<Pixels>,
}

/// Loads a picture once, from a path or a `data:` address.
pub(in crate::workbench) enum Loader {}

impl Asset for Loader {
    type Source = SharedString;
    type Output = Option<Picture>;

    fn load(
        source: SharedString,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            let bytes = read(&source)?;
            let format = format(&bytes)?;
            let scale = match format {
                ImageFormat::Svg => {
                    let tree = resvg::usvg::Tree::from_data(&bytes, &Default::default()).ok()?;
                    let most = tree.size().width().max(tree.size().height());
                    (most <= MOST_SIDE as f32).then_some(SMOOTH)?
                }
                _ => {
                    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes));
                    let (width, height) =
                        reader.with_guessed_format().ok()?.into_dimensions().ok()?;
                    (width.max(height) <= MOST_SIDE).then_some(1.)?
                }
            };
            let image = Image::from_bytes(format, bytes)
                .to_image_data(renderer)
                .ok()?;
            let size = image.size(0).map(|side| px(side.0 as f32 / scale));
            Some(Picture { image, size })
        }
    }
}

fn read(source: &str) -> Option<Vec<u8>> {
    if let Some(data) = source.strip_prefix("data:") {
        return BASE64_STANDARD.decode(data.split_once(',')?.1).ok();
    }
    let is_small = std::fs::metadata(source).ok()?.len() <= MOST_BYTES;
    is_small.then(|| std::fs::read(source).ok())?
}

/// The names and types that extensions give are often wrong.
fn format(bytes: &[u8]) -> Option<ImageFormat> {
    use image::ImageFormat as Known;
    match image::guess_format(bytes) {
        Ok(Known::Png) => Some(ImageFormat::Png),
        Ok(Known::Jpeg) => Some(ImageFormat::Jpeg),
        Ok(Known::Gif) => Some(ImageFormat::Gif),
        Ok(Known::WebP) => Some(ImageFormat::Webp),
        Ok(Known::Bmp) => Some(ImageFormat::Bmp),
        Ok(Known::Ico) => Some(ImageFormat::Ico),
        Ok(_) => None,
        Err(_) => std::str::from_utf8(bytes)
            .is_ok_and(|text| text.contains("<svg"))
            .then_some(ImageFormat::Svg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_from_addresses_and_files() {
        let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'/>";
        let address = format!("data:image/svg+xml;base64,{}", BASE64_STANDARD.encode(svg));
        let bytes = read(&address).unwrap();
        assert_eq!(bytes, svg.as_bytes());
        assert_eq!(super::format(&bytes), Some(ImageFormat::Svg));
        assert_eq!(super::format(b"\x89PNG\r\n\x1a\n"), Some(ImageFormat::Png));
        assert_eq!(super::format(b"hello"), None);
        assert_eq!(read("data:image/png;base64,*"), None);
        assert_eq!(read("data:nothing"), None);
        assert_eq!(read("does/not/exist.png"), None);
    }
}
