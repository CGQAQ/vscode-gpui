//! Decode notebook output off the UI thread. The host retains complete
//! serializer data. A failed preview only falls back to its own text item.
use super::*;
use crate::host::notebook::Preview;
use base64::prelude::*;
use gpui::{FontWeight, HighlightStyle, RenderImage, StyledText};
use image::{ImageDecoder, ImageFormat, ImageReader};
use std::{
    io::Cursor,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const MAX_IMAGE: usize = 1024 * 1024;
const MAX_MARKDOWN: usize = 16 * 1024;
const MAX_PIXELS: usize = 2_097_152;
const BOOK_PIXELS: usize = 8 * 1024 * 1024;

#[derive(Clone, Default)]
pub(super) struct Budget(Arc<AtomicUsize>);

struct Charge(Budget, usize);

impl Drop for Charge {
    fn drop(&mut self) {
        self.0.0.fetch_sub(self.1, Ordering::Relaxed);
    }
}

pub(super) struct Raster {
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
    _pixels: Charge,
}

pub(super) enum Output {
    Text(SharedString),
    Markdown(RichText),
    Raster(Raster),
}

fn bytes(data: &str, max: usize) -> Option<Vec<u8>> {
    if data.len() > max.div_ceil(3) * 4 {
        return None;
    }
    BASE64_STANDARD
        .decode(data)
        .ok()
        .filter(|v| !v.is_empty() && v.len() <= max)
}

fn raster(data: &str, format: ImageFormat, budget: &Budget) -> Option<Raster> {
    let data = bytes(data, MAX_IMAGE)?;
    // Explicit MIME, static frames only. Require the file terminator too, as
    // some decoders otherwise display a partially downloaded image.
    match format {
        ImageFormat::Png if data.ends_with(b"\x00\x00\x00\x00IEND\xaeB\x60\x82") => {}
        ImageFormat::Jpeg if data.ends_with(&[0xff, 0xd9]) => {}
        _ => return None,
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(24 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    let pixels = (w as usize).checked_mul(h as usize)?;
    if !(1..=MAX_PIXELS).contains(&pixels) {
        return None;
    }
    budget
        .0
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
            (used + pixels <= BOOK_PIXELS).then_some(used + pixels)
        })
        .ok()?;
    let charge = Charge(budget.clone(), pixels);
    let orientation = decoder.orientation().ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let mut bgra = image.into_rgba8();
    let (width, height) = bgra.dimensions();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Raster {
        image: Arc::new(RenderImage::new([image::Frame::new(bgra)])),
        width: width as f32,
        height: height as f32,
        _pixels: charge,
    })
}

// StyledText is intentionally inert. Never pass output to a browser, URL
// loader or command handler. Images inside Markdown contribute only alt text.
#[derive(Default)]
pub(super) struct RichText {
    text: String,
    runs: Vec<(Range<usize>, HighlightStyle)>,
}

impl RichText {
    fn parse(data: &str) -> Option<Self> {
        let source = String::from_utf8(bytes(data, MAX_MARKDOWN)?).ok()?;
        // Avoid pathological nesting in Markdown parsers and AST traversal.
        if source.matches(['>', '[', '*', '_', '~']).take(512).count() >= 512 {
            return None;
        }
        let root = markdown::to_mdast(&source, &Default::default()).ok()?;
        let mut result = Self::default();
        result.append(&root, Default::default());
        (!result.text.trim().is_empty()).then_some(result)
    }

    fn append(&mut self, node: &markdown::mdast::Node, mut style: HighlightStyle) {
        use markdown::mdast::Node;
        match node {
            Node::Html(_) | Node::Definition(_) => return,
            Node::Heading(_) | Node::Strong(_) => style.font_weight = Some(FontWeight::BOLD),
            Node::Emphasis(_) => style.font_style = Some(gpui::FontStyle::Italic),
            Node::Code(_) | Node::InlineCode(_) => {
                style.background_color = Some(gpui::rgba(0x80808038).into())
            }
            Node::ListItem(_) => self.text.push_str("• "),
            _ => {}
        }
        if let Some(children) = node.children() {
            for (ix, child) in children.iter().enumerate() {
                if ix > 0
                    && matches!(
                        node,
                        Node::Root(_) | Node::List(_) | Node::ListItem(_) | Node::Blockquote(_)
                    )
                {
                    self.text.push('\n');
                }
                self.append(child, style);
            }
            return;
        }
        let start = self.text.len();
        match node {
            Node::Image(image) => self.text.push_str(&image.alt),
            Node::ImageReference(image) => self.text.push_str(&image.alt),
            Node::Break(_) => self.text.push('\n'),
            _ => self.text.push_str(&node.to_string()),
        }
        if start < self.text.len() && style != HighlightStyle::default() {
            self.runs.push((start..self.text.len(), style));
        }
    }

    pub(super) fn styled(&self) -> StyledText {
        StyledText::new(self.text.clone()).with_highlights(self.runs.clone())
    }
}

fn prepare(item: Preview, budget: &Budget) -> Output {
    let rich = match item.mime.as_str() {
        "image/png" => raster(&item.data, ImageFormat::Png, budget).map(Output::Raster),
        "image/jpeg" => raster(&item.data, ImageFormat::Jpeg, budget).map(Output::Raster),
        "text/markdown" => RichText::parse(&item.data).map(Output::Markdown),
        _ => None,
    };
    rich.unwrap_or_else(|| Output::Text(item.text.into()))
}

impl Cell {
    pub(super) fn update_previews(
        &mut self,
        mut items: Vec<Preview>,
        id: &str,
        budget: &Budget,
        window: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        // Dropping the old task prevents stale kernel updates from replacing
        // newer output, including when the newer output is just plain text.
        self.rendering = None;
        self.rendered.clear();
        self.browsers.clear();
        if items.is_empty() || items.len() > 33 {
            return;
        }
        for (index, item) in items.iter_mut().enumerate() {
            if let Some(info) = item.renderer.take() {
                match renderer::Browser::new(*info, item, id.to_owned(), window, cx) {
                    Ok(browser) => {
                        self.browsers.insert(index, browser);
                    }
                    Err(error) => eprintln!("Notebook renderer unavailable: {error}"),
                }
            }
        }
        let budget = budget.clone();
        let id = id.to_owned();
        let handle = self.handle;
        let load = cx.background_spawn(async move {
            items
                .into_iter()
                .map(|item| prepare(item, &budget))
                .collect::<Vec<_>>()
        });
        self.rendering = Some(cx.spawn(async move |this, cx| {
            let rendered = load.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(ix) = app.notebook_by_id(&id)
                    && let Tab::Notebook(book) = &mut app.tabs[ix]
                    && let Some(cell) = book.cells.iter_mut().find(|cell| cell.handle == handle)
                {
                    cell.rendered = rendered;
                    cx.notify();
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn encoded(w: u32, h: u32, format: ImageFormat) -> String {
        let mut file = Cursor::new(Vec::new());
        let image = image::RgbImage::from_pixel(w, h, image::Rgb([190, 29, 55]));
        image.write_to(&mut file, format).unwrap();
        BASE64_STANDARD.encode(file.into_inner())
    }

    #[test]
    fn static_frames_use_bgra_and_release_their_pixel_budget() {
        let budget = Budget::default();
        assert!(
            raster(
                &BASE64_STANDARD.encode(crate::registry::details::TEST_PNG),
                ImageFormat::Png,
                &budget
            )
            .is_some()
        );
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            let picture = raster(&encoded(4, 3, format), format, &budget).unwrap();
            assert_eq!(budget.0.load(Ordering::Relaxed), 12);
            assert_eq!(picture.image.frame_count(), 1);
            let bgra = picture.image.as_bytes(0).unwrap();
            assert!(bgra[0] < 70 && bgra[2] > 175 && bgra[3] == 255);
        }
        assert_eq!(budget.0.load(Ordering::Relaxed), 0);
        budget.0.store(BOOK_PIXELS - 1, Ordering::Relaxed);
        assert!(raster(&encoded(2, 2, ImageFormat::Png), ImageFormat::Png, &budget).is_none());
    }

    #[test]
    fn reject_oversize_truncated_malformed_or_mislabeled_images() {
        let budget = Budget::default();
        let png = ImageFormat::Png;
        assert!(raster(&encoded(4097, 1, png), png, &budget).is_none());
        assert!(raster(&encoded(2049, 1024, png), png, &budget).is_none());
        assert!(raster(&encoded(2, 1, ImageFormat::Jpeg), png, &budget).is_none());
        let mut data = BASE64_STANDARD.decode(encoded(2, 1, png)).unwrap();
        data.pop();
        assert!(raster(&BASE64_STANDARD.encode(data), png, &budget).is_none());
        assert!(
            raster(
                &BASE64_STANDARD.encode(vec![1; MAX_IMAGE + 1]),
                png,
                &budget
            )
            .is_none()
        );
        assert!(raster("not base64!", png, &budget).is_none());
        assert_eq!(budget.0.load(Ordering::Relaxed), 0);
        for mime in [
            "image/svg+xml",
            "text/html",
            "image/png",
            "application/javascript",
        ] {
            let item = Preview {
                renderer: None,
                text: "fallback".into(),
                mime: mime.into(),
                data: BASE64_STANDARD.encode("<script>unsafe()</script>"),
            };
            assert!(
                matches!(prepare(item,&budget),Output::Text(text) if text.as_ref()=="fallback")
            );
        }
    }

    #[test]
    fn markdown_is_inert_bounded_and_styles_utf8_ranges() {
        let data=BASE64_STANDARD.encode("# **Hello 😀**\n\n[link](command:x) ![alt](file:///etc/passwd)\n\n<script>oops()</script>");
        let doc = RichText::parse(&data).unwrap();
        assert_eq!(doc.text.trim(), "Hello 😀\nlink alt");
        assert_eq!(&doc.text[doc.runs[0].0.clone()], "Hello 😀");
        assert!(RichText::parse(&BASE64_STANDARD.encode("x".repeat(MAX_MARKDOWN + 1))).is_none());
        assert!(RichText::parse(&BASE64_STANDARD.encode(">".repeat(1024))).is_none());
        assert!(RichText::parse(&BASE64_STANDARD.encode([0xff, 0xfe])).is_none());
    }
}
