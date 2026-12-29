//! Decode notebook output off the UI thread. The host retains complete
//! serializer data. A failed preview only falls back to its own text item.
use super::*;
use crate::{host::notebook::Preview, workbench::media::colors::Colors};
use base64::prelude::*;
use gpui::{FontWeight, HighlightStyle, RenderImage, ScrollHandle, px};
use image::{ImageDecoder, ImageFormat, ImageReader};
use std::{
    cell::{LazyCell, OnceCell},
    io::Cursor,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

const MAX_IMAGE: usize = 8 * 1024 * 1024;
const MAX_MARKDOWN: usize = 256 * 1024;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: usize = 4096 * 4096;
const BOOK_PIXELS: usize = 2 * MAX_PIXELS;
/// The host sends 500 outputs of a cell and a note about the rest.
const MAX_PARTS: usize = 501;
const ERROR: &str = "application/vnd.code.notebook.error";

#[derive(Clone, Default)]
pub(super) struct Budget(Arc<AtomicUsize>);

struct Charge(Budget, usize);

impl Drop for Charge {
    fn drop(&mut self) {
        self.0.0.fetch_sub(self.1, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub(super) struct Raster {
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
    _pixels: Arc<Charge>,
}

pub(super) enum Output {
    Text(text::Printed),
    /// The name and message of an error, and its stack.
    Error(SharedString, text::Printed),
    Markdown(RichText),
    Raster(Raster),
    Page(Box<renderer::Page>),
}

/// One output of a cell.
pub(super) struct Part {
    /// The same in all editors of the notebook.
    number: u64,
    /// The name that the host knows it by.
    pub id: String,
    /// Whether there are other ways to show it.
    pub choices: bool,
    pub scrolls: Option<bool>,
    /// Whether the host has more of the text.
    pub cut: bool,
    /// The type of an output that nothing here can show.
    pub lacks: Option<SharedString>,
    /// Whether the stack is shown below a short error.
    pub open: bool,
    /// Whether to show it although it is empty.
    pub forced: bool,
    pub scroll: ScrollHandle,
    pub output: Output,
    /// Text with formulas looks like a Markdown cell once they are read.
    pub formulas: formulas::Formulas,
    pub formatted: OnceCell<Entity<TextViewState>>,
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
    decode(bytes(data, MAX_IMAGE)?, format, budget)
}

/// A picture that is a file or part of a cell.
pub(super) fn picture(data: Vec<u8>, budget: &Budget) -> Option<Raster> {
    let format = image::guess_format(&data).ok()?;
    (data.len() <= MAX_IMAGE).then(|| decode(data, format, budget))?
}

fn decode(data: Vec<u8>, format: ImageFormat, budget: &Budget) -> Option<Raster> {
    // Explicit MIME, static frames only. Require the file terminator too, as
    // some decoders otherwise display a partially downloaded image.
    match format {
        ImageFormat::Png if data.ends_with(b"\x00\x00\x00\x00IEND\xaeB\x60\x82") => {}
        ImageFormat::Jpeg if data.ends_with(&[0xff, 0xd9]) => {}
        _ => return None,
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(96 * 1024 * 1024);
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
    let colors = Colors::of(decoder.icc_profile().ok().flatten());
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let mut bgra = image.into_rgba8();
    colors.show(&mut bgra);
    let (width, height) = bgra.dimensions();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Raster {
        image: Arc::new(RenderImage::new([image::Frame::new(bgra)])),
        width: width as f32,
        height: height as f32,
        _pixels: Arc::new(charge),
    })
}

// StyledText is intentionally inert. Never pass output to a browser, URL
// loader or command handler. Images inside Markdown contribute only alt text.
#[derive(Clone, Default)]
pub(super) struct RichText {
    text: String,
    runs: Vec<(Range<usize>, HighlightStyle)>,
    links: links::Links,
    /// The text once all of it is there.
    whole: SharedString,
    /// What it was written as, if there are formulas or diagrams in it.
    source: Option<SharedString>,
}

impl RichText {
    fn parse(data: &str) -> Option<Self> {
        let source = String::from_utf8(bytes(data, MAX_MARKDOWN)?).ok()?;
        // Avoid pathological nesting in Markdown parsers and AST traversal.
        if source.matches(['>', '[', '*', '_', '~']).take(512).count() >= 512 {
            return None;
        }
        let mut options = markdown::ParseOptions::default();
        options.constructs.gfm_autolink_literal = true;
        let root = markdown::to_mdast(&source, &options).ok()?;
        let mut result = Self::default();
        let named = root.children().into_iter().flatten();
        let named = named.filter_map(|node| match node {
            markdown::mdast::Node::Definition(place) => Some((&*place.identifier, &*place.url)),
            _ => None,
        });
        result.append(&root, Default::default(), &named.collect());
        result.whole = std::mem::take(&mut result.text).into();
        result.source = formulas::has_some(&source).then(|| source.into());
        (!result.whole.trim().is_empty()).then_some(result)
    }

    fn append(
        &mut self,
        node: &markdown::mdast::Node,
        mut style: HighlightStyle,
        named: &BTreeMap<&str, &str>,
    ) {
        use markdown::mdast::Node;
        let first = self.text.len();
        let url = match node {
            Node::Link(link) => Some(&*link.url),
            Node::LinkReference(link) => named.get(&*link.identifier).copied(),
            _ => None,
        };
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
                self.append(child, style, named);
            }
            let words = first..self.text.len();
            if let Some(target) = url.and_then(links::read).filter(|_| !words.is_empty()) {
                self.links.push((words, target));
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

    pub(super) fn text(&self) -> SharedString {
        self.whole.clone()
    }

    pub(super) fn runs(&self) -> &[(Range<usize>, HighlightStyle)] {
        &self.runs
    }

    pub(super) fn links(&self) -> &links::Links {
        &self.links
    }

    pub(super) fn plain(&self) -> &str {
        &self.whole
    }

    pub(super) fn source(&self) -> Option<&SharedString> {
        self.source.as_ref()
    }
}

/// What takes time to prepare.
pub(super) enum Drawing {
    Markdown(RichText),
    Raster(Raster),
}

fn draw(mime: &str, data: &str, budget: &Budget) -> Option<Drawing> {
    match mime {
        "image/png" => raster(data, ImageFormat::Png, budget).map(Drawing::Raster),
        "image/jpeg" => raster(data, ImageFormat::Jpeg, budget).map(Drawing::Raster),
        "text/markdown" | "text/latex" => RichText::parse(data).map(Drawing::Markdown),
        _ => None,
    }
}

/// The outputs that are more than text, by their place.
pub(super) fn drawings(items: &[Preview], budget: &Budget) -> Vec<(usize, Drawing)> {
    let items = items.iter().take(MAX_PARTS).enumerate();
    items
        .filter(|(_, item)| !item.data.is_empty())
        .filter_map(|(ix, item)| Some((ix, draw(&item.mime, &item.data, budget)?)))
        .collect()
}

pub(super) fn parts(items: &mut [Preview], drawings: Vec<(usize, Drawing)>) -> Vec<Part> {
    let mut parts: Vec<_> = items.iter_mut().take(MAX_PARTS).map(Part::new).collect();
    for (ix, drawing) in drawings {
        parts[ix].draw(drawing);
    }
    parts
}

impl Part {
    fn draw(&mut self, drawing: Drawing) {
        self.output = match drawing {
            Drawing::Markdown(text) => Output::Markdown(text),
            Drawing::Raster(raster) => Output::Raster(raster),
        };
    }

    /// Whether the page shows the same text for both. Pictures can differ.
    pub(super) fn looks_like(&self, other: &Self) -> bool {
        match (&self.output, &other.output) {
            (Output::Text(a) | Output::Error(_, a), Output::Text(b) | Output::Error(_, b)) => {
                a.plain() == b.plain()
            }
            (Output::Markdown(a), Output::Markdown(b)) => a.plain() == b.plain(),
            _ => false,
        }
    }

    fn new(item: &mut Preview) -> Self {
        let text = text::Printed::new(&item.text, item.mime == ERROR);
        let output = match (item.renderer.take(), item.header.take()) {
            (Some(info), _) => {
                let (mime, data) = (item.mime.clone(), std::mem::take(&mut item.data));
                Output::Page(Box::new(renderer::Page::new(*info, mime, data, text)))
            }
            (None, Some(header)) => Output::Error(header.into(), text),
            (None, None) => Output::Text(text),
        };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let scroll = ScrollHandle::new();
        scroll.scroll_to_bottom();
        Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            id: std::mem::take(&mut item.id),
            choices: item.choices > 1,
            scrolls: item.scrolls,
            cut: item.cut,
            lacks: item.lacks.then(|| item.mime.clone().into()),
            open: false,
            forced: false,
            scroll,
            output,
            formulas: Default::default(),
            formatted: Default::default(),
        }
    }

    /// What the host has to do for the formulas and diagrams in this output.
    pub(super) fn load_formulas<F: FnOnce() -> formulas::Look>(
        &mut self,
        book: &str,
        look: &LazyCell<formulas::Look, F>,
    ) -> Option<Value> {
        let Output::Markdown(text) = &self.output else {
            return None;
        };
        self.formulas.load(text.source()?, book, look)
    }

    /// The text with formulas in it, once they can be drawn.
    pub(super) fn with_formulas(&self, cx: &mut App) -> Option<Entity<TextViewState>> {
        let Output::Markdown(text) = &self.output else {
            return None;
        };
        let source = text.source().filter(|_| self.formulas.is_read())?;
        let state = self.formatted.get_or_init(|| {
            let text = formulas::prepared(source);
            cx.new(|cx| TextViewState::markdown(&text, cx))
        });
        Some(state.clone())
    }

    /// The same output for another editor.
    fn twin(&self) -> Self {
        let output = match &self.output {
            Output::Text(text) => Output::Text(text.clone()),
            Output::Error(header, stack) => Output::Error(header.clone(), stack.clone()),
            Output::Markdown(text) => Output::Markdown(text.clone()),
            Output::Raster(raster) => Output::Raster(raster.clone()),
            Output::Page(page) => Output::Page(Box::new(page.twin())),
        };
        let scroll = ScrollHandle::new();
        scroll.scroll_to_bottom();
        Self {
            number: self.number,
            id: self.id.clone(),
            choices: self.choices,
            scrolls: self.scrolls,
            cut: self.cut,
            lacks: self.lacks.clone(),
            open: false,
            forced: false,
            scroll,
            output,
            formulas: Default::default(),
            formatted: Default::default(),
        }
    }

    /// Take the place of an output that the cell showed before.
    fn follow(&mut self, old: &Part) {
        // Text that grows keeps showing its end, or the place where the
        // user looks at it.
        let below = old.scroll.max_offset().y + old.scroll.offset().y;
        if below > px(2.) {
            self.scroll = old.scroll.clone();
        }
        self.open = old.open;
        self.forced = old.forced;
        if let (Output::Page(page), Output::Page(old)) = (&mut self.output, &old.output) {
            page.height = old.height;
        }
        if let (Output::Markdown(text), Output::Markdown(before)) = (&self.output, &old.output)
            && text.source() == before.source()
        {
            self.formulas = old.formulas.clone();
            self.formatted = old.formatted.clone();
        }
    }
}

/// Show the outputs that the cell has in another editor. Those that are here
/// already stay as they are.
pub(super) fn follow_all(parts: &mut Vec<Part>, own: &[Part]) {
    let numbers = |parts: &[Part]| parts.iter().map(|part| part.number).collect::<Vec<_>>();
    if parts.is_empty() && own.is_empty() || numbers(parts) == numbers(own) {
        return;
    }
    let mut old: Vec<_> = std::mem::take(parts).into_iter().map(Some).collect();
    for (index, part) in own.iter().enumerate() {
        let is_it = |old: &Option<Part>| old.as_ref().is_some_and(|old| old.number == part.number);
        let here = old.iter_mut().find(|old| is_it(old));
        let here = here.and_then(Option::take);
        parts.push(here.unwrap_or_else(|| {
            let mut next = part.twin();
            if let Some(Some(old)) = old.get(index)
                && old.id == part.id
            {
                next.follow(old);
            }
            next
        }));
    }
}

impl Cell {
    /// Show one output in another way. It keeps its number, so that the other
    /// editors of the notebook leave theirs as it is.
    pub(super) fn present(
        &mut self,
        mut item: Preview,
        view: String,
        budget: Budget,
        cx: &mut Context<Workbench>,
    ) {
        let Some(old) = self.rendered.iter().find(|part| part.id == item.id) else {
            return;
        };
        let number = old.number;
        let data = match item.renderer {
            Some(_) => String::new(),
            None => std::mem::take(&mut item.data),
        };
        let mut part = Part::new(&mut item);
        part.number = number;
        if data.is_empty() {
            return self.replace(part);
        }
        let handle = self.handle;
        let load = cx.background_spawn(async move { draw(&item.mime, &data, &budget) });
        cx.spawn(async move |this, cx| {
            if let Some(drawing) = load.await {
                part.draw(drawing);
            }
            let _ = this.update(cx, |app, cx| {
                let book = app.view_mut(&view);
                let mut cells = book.into_iter().flat_map(|book| &mut book.cells);
                if let Some(cell) = cells.find(|cell| cell.handle == handle) {
                    cell.replace(part);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The output can be gone by now.
    fn replace(&mut self, mut part: Part) {
        let is_it = |old: &&mut Part| old.number == part.number;
        if let Some(old) = self.rendered.iter_mut().find(is_it) {
            part.follow(old);
            *old = part;
        }
    }

    pub(super) fn update_previews(
        &mut self,
        mut items: Vec<Preview>,
        id: &str,
        budget: &Budget,
        cx: &mut Context<Workbench>,
    ) {
        // Dropping the old task prevents stale kernel updates from replacing
        // newer output, including when the newer output is just plain text.
        self.rendering = None;
        if items.is_empty() && !self.output.is_empty() {
            items.push(Preview {
                text: self.output.to_string(),
                ..Default::default()
            });
        }
        items.truncate(MAX_PARTS);
        let mut parts: Vec<_> = items.iter_mut().map(Part::new).collect();
        for (part, old) in parts.iter_mut().zip(&self.rendered) {
            if part.id == old.id {
                part.follow(old);
            }
        }
        let mut items: Vec<_> = items.into_iter().enumerate().collect();
        items.retain(|(_, item)| !item.data.is_empty());
        if items.is_empty() {
            self.rendered = parts;
            return;
        }
        // The outputs from before stay until the pictures are ready. An
        // animation of a kernel would flicker otherwise.
        let budget = budget.clone();
        let id = id.to_owned();
        let handle = self.handle;
        let load = cx.background_spawn(async move {
            let items = items.into_iter();
            items
                .filter_map(|(ix, item)| Some((ix, draw(&item.mime, &item.data, &budget)?)))
                .collect::<Vec<_>>()
        });
        self.rendering = Some(cx.spawn(async move |this, cx| {
            for (ix, drawing) in load.await {
                parts[ix].draw(drawing);
            }
            let _ = this.update(cx, |app, cx| {
                if let Some(ix) = app.notebook_by_id(&id)
                    && let Tab::Notebook(book) = &mut app.tabs[ix]
                    && let Some(cell) = book.cells.iter_mut().find(|cell| cell.handle == handle)
                {
                    cell.rendered = parts;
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
        assert!(raster(&encoded(MAX_SIDE + 1, 1, png), png, &budget).is_none());
        assert!(raster(&encoded(4097, 4096, png), png, &budget).is_none());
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
            let data = BASE64_STANDARD.encode("<script>unsafe()</script>");
            assert!(draw(mime, &data, &budget).is_none());
        }
    }

    #[test]
    fn an_output_keeps_what_the_user_did_to_the_one_before() {
        let part = |mime: &str, header: Option<&str>| {
            let mut item = Preview {
                text: "stack".into(),
                mime: mime.into(),
                header: header.map(str::to_owned),
                choices: 1,
                ..Default::default()
            };
            Part::new(&mut item)
        };
        let mut old = part(ERROR, Some("ValueError"));
        assert!(matches!(&old.output, Output::Error(header, _) if header == "ValueError"));
        assert!(!old.open && !old.choices);
        old.open = true;
        let mut next = part(ERROR, None);
        assert!(matches!(next.output, Output::Text(_)));
        next.follow(&old);
        assert!(next.open);
    }

    #[test]
    fn another_editor_keeps_its_outputs_until_there_are_new_ones() {
        let part = |text: &str, id: &str| {
            let (text, id) = (text.into(), id.into());
            Part::new(&mut Preview {
                text,
                id,
                ..Default::default()
            })
        };
        let texts = |parts: &[Part]| -> Vec<String> {
            let text = |part: &Part| match &part.output {
                Output::Text(text) => format!("{}{}", text.plain(), part.forced),
                _ => unreachable!(),
            };
            parts.iter().map(text).collect()
        };
        let mut own = vec![part("a", "1"), part("b", "2")];
        let mut parts = vec![];
        follow_all(&mut parts, &own);
        assert_eq!(texts(&parts), ["afalse", "bfalse"]);
        parts[0].forced = true;
        parts[1].forced = true;
        follow_all(&mut parts, &own);
        assert_eq!(texts(&parts), ["atrue", "btrue"]);
        // A new text of the same output takes its state, another output not.
        own = vec![part("a", "1"), part("c", "3")];
        follow_all(&mut parts, &own);
        assert_eq!(texts(&parts), ["atrue", "cfalse"]);
        own.remove(0);
        follow_all(&mut parts, &own);
        assert_eq!(texts(&parts), ["cfalse"]);
        follow_all(&mut parts, &[]);
        assert!(parts.is_empty());
    }

    #[test]
    fn markdown_is_inert_bounded_and_styles_utf8_ranges() {
        let data=BASE64_STANDARD.encode("# **Hello 😀**\n\n[link](command:x) ![alt](file:///etc/passwd)\n\n<script>oops()</script>");
        let doc = RichText::parse(&data).unwrap();
        assert_eq!(doc.whole.trim(), "Hello 😀\nlink alt");
        assert_eq!(&doc.whole[doc.runs[0].0.clone()], "Hello 😀");
        assert!(doc.links.is_empty());
        assert!(RichText::parse(&BASE64_STANDARD.encode("x".repeat(MAX_MARKDOWN + 1))).is_none());
        assert!(RichText::parse(&BASE64_STANDARD.encode(">".repeat(1024))).is_none());
        assert!(RichText::parse(&BASE64_STANDARD.encode([0xff, 0xfe])).is_none());
    }

    #[test]
    fn markdown_outputs_have_links_to_pages_files_and_headings() {
        let source = "See [*my* notes](notes.md), [the plan][p], https://a.test/x and [no](data:x).\n\n[p]: #plan\n";
        let doc = RichText::parse(&BASE64_STANDARD.encode(source)).unwrap();
        let links = doc.links().iter();
        let links: Vec<_> = links
            .map(|(at, to)| (&doc.whole[at.clone()], to.clone()))
            .collect();
        use links::Target::{File, Heading, Web};
        let wanted = [
            ("my notes", File("notes.md".into(), None)),
            ("the plan", Heading("plan".into())),
            ("https://a.test/x", Web("https://a.test/x".into())),
        ];
        assert_eq!(links, wanted);
    }
}
