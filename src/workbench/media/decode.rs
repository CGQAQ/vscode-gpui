//! Read picture files. A file can come from anywhere, so its size, its
//! dimensions and what a drawing refers to are checked first. Drawings are
//! never run as pages: scripts do nothing, and nothing outside is loaded.
use super::colors::{self, Colors};
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage,
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    imageops,
    metadata::LoopCount,
};
use resvg::{
    tiny_skia,
    usvg::{self, ImageKind, roxmltree},
};
use std::{
    collections::HashMap,
    io::Cursor,
    num::NonZeroU32,
    sync::{Arc, LazyLock},
    time::Duration,
};

/// The largest file that is read.
pub const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_SIDE: u32 = 100_000;
const MAX_PIXELS: u64 = 128 * 1024 * 1024;
/// Each frame of a moving picture is decoded again and again.
const MAX_FRAME: u64 = 32 * 1024 * 1024;
/// How many pixels are drawn of a drawing.
const MAX_DRAWN: f32 = 16. * 1024. * 1024.;
const MAX_DRAWN_SIDE: f32 = 8192.;
/// Parts of a drawing, with everything that it repeats.
const MAX_PARTS: u64 = 1_000_000;
/// Parts to draw. Patterns and masks are drawn again for each use.
const MAX_WORK: u64 = 50_000_000;
const MAX_DEPTH: usize = 512;
/// Pictures inside of a drawing.
const MAX_INNER: u64 = 16 * 1024 * 1024;
/// Smaller pictures need no smaller copies.
const SMALLEST: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    Broken,
    /// The dimensions, if the file is small enough to know them.
    Large(Option<(u32, u32)>),
    /// Drawing it takes too long.
    Slow,
    /// Git only knows where the picture is.
    Stored,
}

impl Trouble {
    pub fn text(self) -> String {
        match self {
            Self::Broken => "An error occurred while loading the image.".into(),
            Self::Large(Some((w, h))) => {
                format!("The image is not displayed because it is very large ({w}x{h}).")
            }
            Self::Large(None) => {
                let most = MAX_FILE / 1024 / 1024;
                format!("The image is not displayed because its file is larger than {most} MB.")
            }
            Self::Slow => "The image is not displayed because drawing it takes too long.".into(),
            Self::Stored => {
                "The image is stored with Git LFS and is not available for preview.".into()
            }
        }
    }
}

/// Git LFS keeps large files elsewhere, and a short text in their place.
pub fn is_pointer(contents: &[u8]) -> bool {
    contents.len() <= 1024 && contents.starts_with(b"version https://git-lfs.github.com/spec/v1")
}

pub type Loaded<T> = Result<T, Trouble>;

/// The pixels of a picture, and copies of half the size, a quarter and so on.
pub struct Levels {
    pub opaque: bool,
    pub maps: Vec<RgbaImage>,
    /// What the numbers mean. Without one, they are sRGB.
    profile: Option<Arc<[u8]>>,
}

impl Levels {
    fn new(image: RgbaImage) -> Self {
        let opaque = image.pixels().all(|pixel| pixel[3] == 255);
        let mut maps = vec![image];
        while let Some(last) = maps.last()
            && last.width().max(last.height()) > SMALLEST
        {
            maps.push(halve(last, opaque));
        }
        Self {
            opaque,
            maps,
            profile: None,
        }
    }

    fn shown(mut image: RgbaImage, colors: &Colors) -> Self {
        colors.show(&mut image);
        Self {
            profile: colors.profile(),
            ..Self::new(image)
        }
    }
}

/// Every pixel is the mean of up to four. Transparent ones have no color.
fn halve(image: &RgbaImage, opaque: bool) -> RgbaImage {
    let (w, h) = image.dimensions();
    let (row, data) = (w as usize * 4, image.as_raw());
    let (across, down) = (w.div_ceil(2), h.div_ceil(2));
    let mut half = Vec::with_capacity(across as usize * down as usize * 4);
    for y in 0..down as usize {
        let top = y * 2 * row;
        let below = if y * 2 + 1 < h as usize {
            top + row
        } else {
            top
        };
        for x in 0..across as usize {
            let left = x * 8;
            let right = if x * 2 + 1 < w as usize {
                left + 4
            } else {
                left
            };
            let four = [top + left, top + right, below + left, below + right];
            let sum = |channel: usize| -> u32 {
                four.iter().map(|at| u32::from(data[at + channel])).sum()
            };
            let alpha = if opaque { 1020 } else { sum(3) };
            for channel in 0..3 {
                let value = if opaque {
                    (sum(channel) + 2) / 4
                } else {
                    let weighed: u32 = (four.iter())
                        .map(|at| u32::from(data[at + channel]) * u32::from(data[at + 3]))
                        .sum();
                    (weighed + alpha / 2).checked_div(alpha).unwrap_or(0)
                };
                half.push(value as u8);
            }
            half.push(((alpha + 2) / 4) as u8);
        }
    }
    RgbaImage::from_raw(across, down, half).unwrap()
}

/// A picture made of shapes.
pub struct Drawing {
    tree: usvg::Tree,
    /// From the sizes in the file to the pixels of the picture.
    times: f32,
}

impl Drawing {
    /// How finely to draw it, so that it is sharp at this scale.
    pub fn density(size: (u32, u32), scale: f32) -> f32 {
        let (w, h) = (size.0 as f32, size.1 as f32);
        let most = (MAX_DRAWN / (w * h)).sqrt().min(MAX_DRAWN_SIDE / w.max(h));
        2f32.powf(scale.max(0.01).log2().ceil()).min(most)
    }

    pub fn draw(&self, size: (u32, u32), density: f32) -> Loaded<Levels> {
        let [w, h] = [size.0, size.1].map(|side| (side as f32 * density).round().max(1.) as u32);
        let mut map = tiny_skia::Pixmap::new(w, h).ok_or(Trouble::Broken)?;
        let times = self.times * density;
        let scale = tiny_skia::Transform::from_scale(times, times);
        resvg::render(&self.tree, scale, &mut map.as_mut());
        let image = RgbaImage::from_raw(w, h, map.take_demultiplied()).ok_or(Trouble::Broken)?;
        Ok(Levels::shown(image, &Colors::of(None)))
    }
}

pub enum Content {
    Pixels(Arc<Levels>),
    /// The first frame of a picture that may have more.
    Moving(Arc<Levels>),
    Drawing(Arc<Drawing>),
}

pub struct Picture {
    /// The size at 100%.
    pub size: (u32, u32),
    /// It has no size of its own.
    pub grows: bool,
    pub format: Option<ImageFormat>,
    pub bytes: Arc<[u8]>,
    pub content: Content,
}

fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_PIXELS * 8);
    limits
}

impl Picture {
    /// `name` tells drawings from other files. Everything else is known by
    /// its first bytes.
    pub fn read(name: &str, bytes: impl Into<Arc<[u8]>>) -> Loaded<Self> {
        let bytes = bytes.into();
        if name.to_ascii_lowercase().ends_with(".svg") {
            return Self::read_drawing(bytes);
        }
        let format = image::guess_format(&bytes).map_err(|_| Trouble::Broken)?;
        #[cfg(any(target_os = "macos", windows))]
        if format == ImageFormat::Avif {
            let image = super::system::decode(&bytes)?;
            return Ok(Self {
                size: image.dimensions(),
                grows: false,
                format: Some(format),
                content: Content::Pixels(Arc::new(Levels::shown(image, &Colors::of(None)))),
                bytes,
            });
        }
        let reader = || {
            let mut reader = ImageReader::with_format(Cursor::new(&bytes[..]), format);
            reader.limits(limits());
            reader
        };
        let size = reader().into_dimensions().map_err(|_| Trouble::Broken)?;
        check(size)?;
        let mut decoder = reader().into_decoder().map_err(|_| Trouble::Broken)?;
        let orientation = decoder.orientation().map_err(|_| Trouble::Broken)?;
        let colors = Colors::of(decoder.icc_profile().ok().flatten());
        let mut image = DynamicImage::from_decoder(decoder).map_err(|_| Trouble::Broken)?;
        image.apply_orientation(orientation);
        let image = image.into_rgba8();
        let size = image.dimensions();
        let levels = Arc::new(Levels::shown(image, &colors));
        let moves = u64::from(size.0) * u64::from(size.1) <= MAX_FRAME && moves(&bytes, format);
        Ok(Self {
            size,
            grows: false,
            format: Some(format),
            content: if moves {
                Content::Moving(levels)
            } else {
                Content::Pixels(levels)
            },
            bytes,
        })
    }

    fn read_drawing(bytes: Arc<[u8]>) -> Loaded<Self> {
        let text = std::str::from_utf8(&bytes).map_err(|_| Trouble::Broken)?;
        let xml = parse(text).ok_or(Trouble::Broken)?;
        let root = xml.root_element();
        let fixed = |name| {
            root.attribute(name)
                .is_some_and(|v| !v.trim().ends_with('%'))
        };
        let grows = !fixed("width") && !fixed("height");
        let mut options = usvg::Options {
            font_size: 16.,
            default_size: tiny_skia::Size::from_wh(300., 150.).unwrap(),
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: Box::new(inner_picture),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        if text.contains("text") {
            options.fontdb = FONTS.clone();
        }
        let tree = usvg::Tree::from_xmltree(&xml, &options).map_err(|_| Trouble::Broken)?;
        let (w, h) = (tree.size().width(), tree.size().height());
        // Browsers give a drawing without a size this much room.
        let times = if grows { (300. / w).min(150. / h) } else { 1. };
        let size = ((w * times).round().max(1.), (h * times).round().max(1.));
        if size.0.max(size.1) > MAX_SIDE as f32 {
            return Err(Trouble::Large(Some((size.0 as u32, size.1 as u32))));
        }
        drop(xml);
        Ok(Self {
            size: (size.0 as u32, size.1 as u32),
            grows,
            format: None,
            content: Content::Drawing(Arc::new(Drawing { tree, times })),
            bytes,
        })
    }

    /// The middle of the picture as a small square, in the order of colors that
    /// GPUI wants.
    pub fn square(&self, side: u32) -> Loaded<RgbaImage> {
        let drawn;
        let levels = match &self.content {
            Content::Pixels(levels) | Content::Moving(levels) => &**levels,
            Content::Drawing(drawing) => {
                let scale = side as f32 / self.size.0.min(self.size.1) as f32;
                drawn = drawing.draw(self.size, Drawing::density(self.size, scale))?;
                &drawn
            }
        };
        let least = |map: &RgbaImage| map.width().min(map.height());
        let enough = levels.maps.iter().rev().find(|map| least(map) >= side);
        let map = enough.unwrap_or(&levels.maps[0]);
        let part = least(map);
        let (x, y) = ((map.width() - part) / 2, (map.height() - part) / 2);
        let mut part = imageops::crop_imm(map, x, y, part, part).to_image();
        let times = |channel: u8, by: u8| (u32::from(channel) * u32::from(by) / 255) as u8;
        // Transparent pixels must not color their neighbors.
        for pixel in part.pixels_mut().filter(|pixel| pixel[3] < 255) {
            let [red, green, blue, alpha] = pixel.0;
            pixel.0 = [
                times(red, alpha),
                times(green, alpha),
                times(blue, alpha),
                alpha,
            ];
        }
        let mut small = imageops::resize(&part, side, side, imageops::FilterType::Triangle);
        for pixel in small.pixels_mut() {
            let [red, green, blue, alpha] = pixel.0.map(u32::from);
            let back =
                |channel: u32| (channel * 255).checked_div(alpha).unwrap_or(0).min(255) as u8;
            pixel.0 = [back(blue), back(green), back(red), alpha as u8];
        }
        Ok(small)
    }

    /// The picture as a PNG file, the way it looks now.
    pub fn png(&self, shown: Option<&Levels>) -> Loaded<Vec<u8>> {
        if self.format == Some(ImageFormat::Png) && !matches!(self.content, Content::Moving(_)) {
            return Ok(self.bytes.to_vec());
        }
        let drawn;
        let levels = match (&self.content, shown) {
            (Content::Drawing(drawing), _) => {
                drawn = drawing.draw(self.size, Drawing::density(self.size, 1.))?;
                &drawn
            }
            (_, Some(levels)) => levels,
            (Content::Pixels(levels) | Content::Moving(levels), None) => levels,
        };
        colors::png(&levels.maps[0], levels.profile.as_deref()).map_err(|_| Trouble::Broken)
    }
}

pub fn check((w, h): (u32, u32)) -> Loaded<()> {
    if w == 0 || h == 0 {
        Err(Trouble::Broken)
    } else if w.max(h) > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        Err(Trouble::Large(Some((w, h))))
    } else {
        Ok(())
    }
}

static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

fn parse(text: &str) -> Option<roxmltree::Document<'_>> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: MAX_PARTS as u32,
        ..Default::default()
    };
    let xml = roxmltree::Document::parse_with_options(text, options).ok()?;
    let ids = xml
        .descendants()
        .filter_map(|node| Some((node.attribute("id")?, node)));
    let ids = ids.collect();
    let count = |all| parts(xml.root_element(), all, &ids, &mut HashMap::new(), 0);
    (count(false) <= MAX_PARTS && count(true) <= MAX_WORK).then_some(xml)
}

type Node<'a> = roxmltree::Node<'a, 'a>;

/// How many parts there are when everything that is used again is repeated. A
/// short file can ask for more than fits into memory. `all` counts patterns
/// and masks too.
fn parts<'a>(
    node: Node<'a>,
    all: bool,
    ids: &HashMap<&str, Node<'a>>,
    known: &mut HashMap<roxmltree::NodeId, u64>,
    depth: usize,
) -> u64 {
    if depth > MAX_DEPTH {
        return u64::MAX;
    }
    if let Some(count) = known.get(&node.id()) {
        return *count;
    }
    // A part that repeats itself is left out later.
    known.insert(node.id(), 0);
    let mut count = 1u64;
    for child in node.children().filter(Node::is_element) {
        count = count.saturating_add(parts(child, all, ids, known, depth + 1));
    }
    for attribute in node.attributes() {
        let value = attribute.value();
        let id = match value.trim().strip_prefix('#') {
            Some(id) if attribute.name() == "href" => id,
            _ => match value.split_once("url(") {
                Some((_, rest)) if all => (rest.split(')').next().unwrap_or(""))
                    .trim_matches(['"', '\'', ' '])
                    .trim_start_matches('#'),
                _ => continue,
            },
        };
        if let Some(other) = ids.get(id) {
            count = count.saturating_add(parts(*other, all, ids, known, depth + 1));
        }
    }
    known.insert(node.id(), count);
    count
}

/// A picture that is written into a drawing.
fn inner_picture(kind: &str, data: Arc<Vec<u8>>, options: &usvg::Options) -> Option<ImageKind> {
    let Ok(format) = image::guess_format(&data) else {
        if !kind.starts_with("image/svg") && kind != "text/plain" {
            return None;
        }
        parse(std::str::from_utf8(&data).ok()?)?;
        let tree = usvg::Tree::from_data_nested(&data, options).ok()?;
        return Some(ImageKind::SVG(tree));
    };
    let reader = ImageReader::with_format(Cursor::new(&data[..]), format);
    let (w, h) = reader.into_dimensions().ok()?;
    if u64::from(w) * u64::from(h) > MAX_INNER {
        return None;
    }
    Some(match format {
        ImageFormat::Png => ImageKind::PNG(data),
        ImageFormat::Jpeg => ImageKind::JPEG(data),
        ImageFormat::Gif => ImageKind::GIF(data),
        ImageFormat::WebP => ImageKind::WEBP(data),
        _ => return None,
    })
}

fn moves(bytes: &[u8], format: ImageFormat) -> bool {
    match format {
        ImageFormat::Gif => true,
        ImageFormat::Png => PngDecoder::new(Cursor::new(bytes))
            .and_then(|png| png.is_apng())
            .unwrap_or(false),
        ImageFormat::WebP => {
            WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|webp| webp.has_animation())
        }
        _ => false,
    }
}

/// One frame and how long to show it.
pub type Frame = (Arc<Levels>, Duration);

/// Read the frames of a moving picture, one at a time, as often as it wants to
/// be shown. The thread waits while nobody takes them.
pub fn play(bytes: Arc<[u8]>, format: ImageFormat) -> async_channel::Receiver<Frame> {
    let (send, frames) = async_channel::bounded(1);
    let run = move || {
        let mut round = 1;
        while let Some((again, count)) = play_once(&bytes, format, &send) {
            if count < 2 || matches!(again, LoopCount::Finite(times) if round >= times.get()) {
                break;
            }
            round = round.saturating_add(1);
        }
    };
    let thread = std::thread::Builder::new().name("moving picture".into());
    let _ = thread.spawn(run);
    frames
}

fn play_once(
    bytes: &[u8],
    format: ImageFormat,
    send: &async_channel::Sender<Frame>,
) -> Option<(LoopCount, usize)> {
    let data = Cursor::new(bytes);
    let mut profile = None;
    let (again, frames) = match format {
        ImageFormat::Gif => {
            let mut gif = GifDecoder::new(data).ok()?;
            gif.set_limits(limits()).ok()?;
            (gif_rounds(bytes, gif.loop_count()), gif.into_frames())
        }
        ImageFormat::Png => {
            let mut png = PngDecoder::with_limits(data, limits()).ok()?;
            profile = png.icc_profile().ok().flatten();
            let png = png.apng().ok()?;
            (png.loop_count(), png.into_frames())
        }
        ImageFormat::WebP => {
            let mut webp = WebPDecoder::new(data).ok()?;
            profile = webp.icc_profile().ok().flatten();
            (webp.loop_count(), webp.into_frames())
        }
        _ => return None,
    };
    let colors = Colors::of(profile);
    let mut count = 0;
    for frame in frames {
        // A damaged file stops at its last good frame.
        let frame = frame.ok()?;
        let pause = pause(frame.delay().into());
        let levels = Levels::shown(frame.into_buffer(), &colors);
        send.send_blocking((Arc::new(levels), pause)).ok()?;
        count += 1;
    }
    Some((again, count))
}

/// A GIF without a count is shown once. Else it counts what follows the first
/// time, as browsers have always done.
fn gif_rounds(bytes: &[u8], count: LoopCount) -> LoopCount {
    let named = |name: &[u8]| bytes.windows(name.len()).any(|part| part == name);
    let times = match count {
        LoopCount::Finite(times) => times.saturating_add(1),
        _ if named(b"NETSCAPE2.0") || named(b"ANIMEXTS1.0") => return LoopCount::Infinite,
        _ => NonZeroU32::MIN,
    };
    LoopCount::Finite(times)
}

/// Browsers slow down pictures that want to be as fast as possible.
fn pause(wanted: Duration) -> Duration {
    if wanted <= Duration::from_millis(10) {
        Duration::from_millis(100)
    } else {
        wanted
    }
}

/// Run work on drawings away from the window. They can be nested deeply, and
/// no work can be interrupted, so the answer comes after a while either way.
pub fn aside<T, F>(
    background: &gpui::BackgroundExecutor,
    work: F,
) -> impl Future<Output = Loaded<T>> + use<T, F>
where
    T: Send + 'static,
    F: FnOnce() -> Loaded<T> + Send + 'static,
{
    let (send, answer) = async_channel::bounded(2);
    let late = send.clone();
    let clock = background.clone();
    let timer = background.spawn(async move {
        clock.timer(Duration::from_secs(20)).await;
        let _ = late.try_send(Err(Trouble::Slow));
    });
    let thread = std::thread::Builder::new()
        .name("picture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let _ = send.try_send(work());
        });
    async move {
        let answer = match thread {
            Ok(_) => answer.recv().await.unwrap_or(Err(Trouble::Broken)),
            Err(_) => Err(Trouble::Broken),
        };
        drop(timer);
        answer
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
/// An AVIF picture: 64 × 48, red on the left and transparent on the right.
pub(super) fn avif() -> Vec<u8> {
    use base64::prelude::*;
    let sample = "\
AAAAGGZ0eXBhdmlmAAAAAG1pZjFtaWFmAAABaG1ldGEAAAAAAAAAIWhkbHIAAAAAAAAAAHBpY3QAAAAAAAAA\
AAAAAAAAAAAADnBpdG0AAAAAAAEAAAAsaWxvYwAAAABEAAACAAIAAAABAAABiAAAACkAAQAAAAEAAAGxAAAA\
QwAAADhpaW5mAAAAAAACAAAAFWluZmUCAAAAAAEAAGF2MDEAAAAAFWluZmUCAAAAAAIAAGF2MDEAAAAAGmly\
ZWYAAAAAAAAADmF1eGwAAgABAAEAAACvaXBycAAAAIppcGNvAAAAFGlzcGUAAAAAAAAAQAAAADAAAAAMYXYx\
Q4E/AAAAAAAQcGl4aQAAAAADCAgIAAAADGF2MUOBHxwAAAAADnBpeGkAAAAAAQgAAAA4YXV4QwAAAAB1cm46\
bXBlZzptcGVnQjpjaWNwOnN5c3RlbXM6YXV4aWxpYXJ5OmFscGhhAAAAAB1pcG1hAAAAAAAAAAIAAQMBggMA\
AgQBhAYFAAAAdG1kYXQSAAoGH9V/vLVAMh1kqiGAAEAAIAAAAAAAAAAAAAEAMZNlhxTls21SQBIACgk/1X+8\
tAQ0G0AyNGSqI0kvFQTAACAAEAAAAAAAAAAAAAAioAZENo/IvwI9vwMxQrLU3/3QNbCwczLPpKm37hg=";
    BASE64_STANDARD.decode(sample).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Rgba, codecs::gif::GifEncoder};

    fn encoded(image: &RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(vec![]);
        if format == ImageFormat::Jpeg {
            let rgb = DynamicImage::ImageRgba8(image.clone()).into_rgb8();
            rgb.write_to(&mut bytes, format).unwrap();
        } else {
            image.write_to(&mut bytes, format).unwrap();
        }
        bytes.into_inner()
    }

    fn pixels(picture: &Picture) -> &Levels {
        match &picture.content {
            Content::Pixels(levels) | Content::Moving(levels) => levels,
            Content::Drawing(_) => panic!("a drawing"),
        }
    }

    fn drawn(svg: &str, density: f32) -> (Picture, Levels) {
        let picture = Picture::read("a.svg", svg.as_bytes()).unwrap();
        let Content::Drawing(drawing) = &picture.content else {
            panic!("no drawing")
        };
        let levels = drawing.draw(picture.size, density).unwrap();
        (picture, levels)
    }

    #[test]
    fn formats_are_known_by_their_bytes() {
        let image = RgbaImage::from_pixel(6, 4, Rgba([200, 30, 40, 255]));
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Bmp,
            ImageFormat::Ico,
            ImageFormat::WebP,
            ImageFormat::Gif,
        ] {
            // The name is wrong on purpose.
            let picture = Picture::read("a.png", encoded(&image, format)).unwrap();
            assert_eq!((picture.size, picture.format), ((6, 4), Some(format)));
            assert_eq!(
                matches!(picture.content, Content::Moving(_)),
                format == ImageFormat::Gif
            );
            let pixel = pixels(&picture).maps[0].get_pixel(3, 2);
            assert!(pixel[0].abs_diff(200) < 4 && pixel[3] == 255, "{format:?}");
            let png = picture.png(None).unwrap();
            assert_eq!(image::guess_format(&png).unwrap(), ImageFormat::Png);
        }
        assert_eq!(
            Picture::read("a.png", b"text".to_vec()).err(),
            Some(Trouble::Broken)
        );
        assert_eq!(
            Picture::read("a.svg", b"<svg".to_vec()).err(),
            Some(Trouble::Broken)
        );
    }

    #[test]
    fn files_with_a_color_profile_show_their_true_colors() {
        use image::{ExtendedColorType, ImageEncoder, codecs::jpeg::JpegEncoder};
        let profile = moxcms::ColorProfile::new_display_p3().encode().unwrap();
        // The purest red of sRGB, in the numbers of a screen with more colors.
        let image = RgbaImage::from_pixel(16, 16, Rgba([234, 51, 35, 255]));
        let png = colors::png(&image, Some(&profile)).unwrap();
        let mut jpeg = vec![];
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, 100);
        encoder.set_icc_profile(profile).unwrap();
        let rgb = DynamicImage::ImageRgba8(image.clone()).into_rgb8();
        (encoder.write_image(&rgb, 16, 16, ExtendedColorType::Rgb8)).unwrap();
        for file in [png, jpeg] {
            let picture = Picture::read("a", file.clone()).unwrap();
            let [r, g, b, a] = pixels(&picture).maps[0].get_pixel(8, 8).0;
            assert!(r > 248 && g < 16 && b < 16 && a == 255, "{r} {g} {b} {a}");
            let copy = Picture::read("a", picture.png(None).unwrap()).unwrap();
            assert_eq!(pixels(&copy).maps[0], pixels(&picture).maps[0]);
        }
        let plain = Picture::read("a", colors::png(&image, None).unwrap()).unwrap();
        assert_eq!(pixels(&plain).maps[0], image);
    }

    #[test]
    fn small_squares_show_the_middle() {
        let image = RgbaImage::from_fn(300, 100, |x, _| match x {
            100..150 => Rgba([200, 100, 0, 255]),
            150..200 => Rgba([0, 0, 0, 0]),
            _ => Rgba([1, 2, 3, 255]),
        });
        let picture = Picture::read("a.png", encoded(&image, ImageFormat::Png)).unwrap();
        let small = picture.square(20).unwrap();
        assert_eq!(small.dimensions(), (20, 20));
        assert_eq!(small.get_pixel(2, 10).0, [0, 100, 200, 255]);
        assert_eq!(small.get_pixel(17, 10).0[3], 0);
        // Colors stay the same where the picture gets transparent.
        let edge = small.pixels().find(|pixel| (1..255).contains(&pixel[3]));
        assert!(edge.is_none_or(|pixel| pixel[2].abs_diff(200) < 9 && pixel[0] == 0));

        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="8" height="4" fill="#ff0000"/></svg>"##;
        let small = Picture::read("a.svg", svg.as_bytes())
            .unwrap()
            .square(96)
            .unwrap();
        assert_eq!(small.get_pixel(50, 50).0, [0, 0, 255, 255]);
    }

    #[test]
    fn places_of_large_files_are_known() {
        let pointer = b"version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 9\n";
        assert!(is_pointer(pointer));
        assert!(!is_pointer(&pointer.repeat(20)) && !is_pointer(b"version 1"));
    }

    #[test]
    fn dimensions_are_checked_before_the_pixels() {
        let mut png = encoded(&RgbaImage::new(1, 1), ImageFormat::Png);
        png[16..24].copy_from_slice(&[0, 0, 0x80, 0, 0, 0, 0x80, 0]);
        // The checksum of the header covers its name and its 13 bytes.
        let sum = miniz_crc(&png[12..29]);
        png[29..33].copy_from_slice(&sum.to_be_bytes());
        let trouble = Picture::read("a.png", png).err().unwrap();
        assert_eq!(trouble, Trouble::Large(Some((32768, 32768))));
        assert!(trouble.text().ends_with("very large (32768x32768)."));
    }

    fn miniz_crc(bytes: &[u8]) -> u32 {
        let mut sum = !0u32;
        for byte in bytes {
            sum ^= u32::from(*byte);
            for _ in 0..8 {
                sum = (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg());
            }
        }
        !sum
    }

    #[test]
    fn halves_leave_out_the_color_of_transparent_pixels() {
        let mut image = RgbaImage::from_pixel(3, 1, Rgba([0, 0, 0, 0]));
        image.put_pixel(0, 0, Rgba([240, 100, 0, 255]));
        let half = halve(&image, false);
        assert_eq!(half.dimensions(), (2, 1));
        assert_eq!(half.get_pixel(0, 0), &Rgba([240, 100, 0, 128]));
        assert_eq!(half.get_pixel(1, 0)[3], 0);
        let levels = Levels::new(RgbaImage::from_pixel(1000, 20, Rgba([1, 2, 3, 255])));
        let sizes: Vec<_> = levels.maps.iter().map(RgbaImage::dimensions).collect();
        assert_eq!(sizes, [(1000, 20), (500, 10), (250, 5)]);
        assert!(levels.opaque && levels.maps[2].get_pixel(249, 4) == &Rgba([1, 2, 3, 255]));
    }

    #[test]
    fn moving_pictures_repeat_as_often_as_they_ask() {
        let frame = |shade, ms| {
            let image = RgbaImage::from_pixel(2, 2, Rgba([shade, shade, shade, 255]));
            image::Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(ms, 1))
        };
        let gif = |repeat, shades: &[u8]| {
            let mut bytes = vec![];
            let mut gif = GifEncoder::new(&mut bytes);
            if let Some(repeat) = repeat {
                gif.set_repeat(repeat).unwrap();
            }
            for shade in shades {
                gif.encode_frame(frame(*shade, if *shade == 0 { 0 } else { 50 }))
                    .unwrap();
            }
            drop(gif);
            let bytes: Arc<[u8]> = bytes.into();
            let frames = play(bytes, ImageFormat::Gif);
            std::iter::from_fn(move || frames.recv_blocking().ok())
                .take(5)
                .map(|frame| (frame.0.maps[0].get_pixel(0, 0)[0], frame.1.as_millis()))
                .collect::<Vec<_>>()
        };
        use image::codecs::gif::Repeat;
        let round = [(0, 100), (255, 50)];
        assert_eq!(gif(None, &[0, 255]), round);
        assert_eq!(
            gif(Some(Repeat::Finite(1)), &[0, 255]),
            [round, round].concat()
        );
        assert_eq!(gif(Some(Repeat::Infinite), &[0, 255]).len(), 5);
        assert_eq!(gif(Some(Repeat::Infinite), &[0]).len(), 1);
    }

    #[test]
    fn drawings_have_a_size_or_fill_the_viewer() {
        let shape = r##"<rect width="8" height="8" fill="#ff0000"/>"##;
        let open = r#"<svg xmlns="http://www.w3.org/2000/svg""#;
        let fixed = format!(r#"{open} width="16" height="8">{shape}</svg>"#);
        let (picture, levels) = drawn(&fixed, 2.);
        assert_eq!((picture.size, picture.grows), ((16, 8), false));
        assert_eq!(levels.maps[0].dimensions(), (32, 16));
        assert_eq!(levels.maps[0].get_pixel(4, 4), &Rgba([255, 0, 0, 255]));
        assert_eq!(levels.maps[0].get_pixel(20, 4)[3], 0);
        let open_size = format!(r#"{open} viewBox="0 0 16 16" width="100%">{shape}</svg>"#);
        let (picture, levels) = drawn(&open_size, 1.);
        assert_eq!((picture.size, picture.grows), ((150, 150), true));
        assert_eq!(levels.maps[0].get_pixel(70, 70), &Rgba([255, 0, 0, 255]));
        assert_eq!(Drawing::density((100, 100), 1.5), 2.);
        assert_eq!(Drawing::density((100, 100), 0.3), 0.5);
        assert_eq!(Drawing::density((8192, 100), 20.), 1.);
    }

    #[test]
    fn drawings_load_nothing_and_cannot_repeat_without_end() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("red.png");
        let red = encoded(
            &RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 255])),
            ImageFormat::Png,
        );
        std::fs::write(&file, &red).unwrap();
        let open = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">"#;
        let image = |link: &str| {
            let svg = format!(r#"{open}<image href="{link}" width="8" height="8"/></svg>"#);
            drawn(&svg, 1.).1.maps[0].get_pixel(4, 4)[3]
        };
        assert_eq!(image(&file.display().to_string()), 0);
        assert_eq!(image("https://example.com/red.png"), 0);
        use base64::prelude::*;
        let written = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&red));
        assert_eq!(image(&written), 255);

        // Ten times as many with each line.
        let mut svg = format!(r#"{open}<defs><rect id="a0" width="1" height="1"/>"#);
        for level in 1..12 {
            let last = level - 1;
            let uses = format!(r##"<use href="#a{last}"/>"##).repeat(10);
            svg += &format!(r#"<g id="a{level}">{uses}</g>"#);
        }
        svg += r##"</defs><use href="#a11"/></svg>"##;
        assert_eq!(
            Picture::read("a.svg", svg.as_bytes()).err(),
            Some(Trouble::Broken)
        );
        // Something that uses itself is left out.
        let round = format!(r##"{open}<g id="a"><use href="#a"/></g></svg>"##);
        assert!(Picture::read("a.svg", round.as_bytes()).is_ok());
        let deep = format!("{open}{}{}</svg>", "<g>".repeat(5000), "</g>".repeat(5000));
        assert_eq!(
            Picture::read("a.svg", deep.as_bytes()).err(),
            Some(Trouble::Broken)
        );
    }
}
