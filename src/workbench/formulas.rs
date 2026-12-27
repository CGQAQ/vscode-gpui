//! Formulas in Markdown that the window draws itself. The extension host reads
//! their source, as it does for the preview of a Markdown file. Diagrams go the
//! same way.
mod diagrams;
mod layout;
mod shape;
mod source;
mod strokes;
mod tree;

use super::*;
use crate::theme;
use crate::workbench::locale::Tooltip;
use crate::workbench::view::roles::Spoken as _;
use gpui::{
    AnyElement, App, Div, Font, Pixels, Role, Stateful, Task, WeakEntity, canvas, div, font, point,
    prelude::*, px, rgb,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext,
    MarkdownPlugin,
};
use std::cell::LazyCell;
use std::collections::{HashMap, HashSet};
use std::sync::{
    Arc, Mutex, OnceLock, PoisonError,
    atomic::{AtomicU64, Ordering},
};

use crate::host::Diagram;
pub(super) use diagrams::{Look, look};
pub(super) use source::{has_some, prepared};

/// A formula in a text, and whether it stands in a line of its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Wanted {
    text: SharedString,
    display: bool,
}

/// What a drawing depends on.
type Setting = (u32, gpui::Hsla);

struct Formula {
    tree: tree::Node,
    drawn: Mutex<Option<(Setting, Arc<layout::Drawing>)>>,
}

#[derive(Clone)]
enum State {
    Read(Arc<Formula>),
    /// Why it can't be read.
    Wrong(SharedString),
}

type Shelf = Arc<Mutex<HashMap<Wanted, State>>>;

/// The formulas and diagrams of one text.
#[derive(Clone, Default)]
pub(super) struct Formulas {
    text: Option<SharedString>,
    asked: Vec<Wanted>,
    request: u64,
    /// Whether the host has answered for this text.
    ready: bool,
    shelf: Shelf,
    diagrams: diagrams::Diagrams,
}

/// The fonts for formulas that there can be, the best first.
const MATH: [&str; 8] = [
    "Cambria Math",
    "STIX Two Math",
    "Latin Modern Math",
    "TeX Gyre Termes Math",
    "DejaVu Math TeX Gyre",
    "Noto Sans Math",
    "STIXGeneral",
    "Times New Roman",
];
const WORDS: [&str; 6] = [
    "Cambria",
    "STIX Two Text",
    "Latin Modern Roman",
    "Times New Roman",
    "Liberation Serif",
    "DejaVu Serif",
];

fn fonts(style: &gpui::TextStyle, cx: &App) -> layout::Fonts {
    static NAMES: OnceLock<[Option<&str>; 2]> = OnceLock::new();
    let [math, words] = NAMES.get_or_init(|| {
        let all: HashSet<String> = cx.text_system().all_font_names().into_iter().collect();
        let first = |names: &[&'static str]| names.iter().copied().find(|name| all.contains(*name));
        [first(&MATH), first(&WORDS)]
    });
    let plain = style.font();
    let named = |name: &Option<&'static str>| Font {
        fallbacks: plain.fallbacks.clone(),
        ..font(name.unwrap_or(".SystemUIFont"))
    };
    layout::Fonts {
        math: named(math),
        words: named(words),
        code: font(cx.theme().mono_font_family.clone()),
        plain,
    }
}

impl Formula {
    fn drawing(
        &self,
        display: bool,
        style: &gpui::TextStyle,
        size: Pixels,
        w: &Window,
        cx: &App,
    ) -> Arc<layout::Drawing> {
        // The letters of these fonts are smaller than those of the text around.
        let em = f32::from(size) * 1.15;
        let setting = (em.to_bits(), style.color);
        let mut drawn = self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((old, drawing)) = &*drawn
            && *old == setting
        {
            return drawing.clone();
        }
        let fonts = fonts(style, cx);
        let drawing = layout::draw(&self.tree, em, display, style.color, &fonts, w);
        let drawing = Arc::new(drawing);
        *drawn = Some((setting, drawing.clone()));
        drawing
    }
}

/// The source of a formula that nobody can read, in the color of errors.
fn mistake(node: &MarkdownNode, wanted: &Wanted, problem: SharedString, cx: &App) -> Stateful<Div> {
    let color = theme::named(cx, "errorForeground", theme::palette(cx).editor);
    let id = node.source_range().map_or(0, |range| range.start);
    div()
        .id(("mistake", id))
        .named(Role::Label, format!("{}, {problem}", wanted.text))
        .tooltip(move |w, cx| Tooltip::new(problem.clone()).build(w, cx))
        .text_color(rgb(color))
        .font_family(cx.theme().mono_font_family.clone())
        .child(wanted.text.replace('\n', " "))
}

impl Formulas {
    /// Read a new text, or the same one with diagrams that look different now.
    /// This is what the host has to do for it.
    pub(super) fn load<F: FnOnce() -> Look>(
        &mut self,
        text: &SharedString,
        book: &str,
        look: &LazyCell<Look, F>,
    ) -> Option<Value> {
        let is_same = self.text.as_ref() == Some(text);
        if is_same && (self.diagrams.is_empty() || !self.diagrams.is_old(look)) {
            return None;
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.text = Some(text.clone());
        self.ready &= is_same;
        let (formulas, diagrams) = source::all(&prepared(text));
        self.asked = formulas;
        self.request = NEXT.fetch_add(1, Ordering::Relaxed);
        let diagrams = if diagrams.is_empty() {
            self.diagrams = Default::default();
            Value::Null
        } else {
            self.diagrams.ask(diagrams, look)
        };
        let wanted = self.asked.iter();
        let wanted: Vec<_> = wanted
            .map(|wanted| (&*wanted.text, wanted.display))
            .collect();
        (!wanted.is_empty() || !diagrams.is_null()).then(|| {
            json!({"type":"notebook", "op":"formulas", "id":book, "request":self.request,
                "formulas":wanted, "diagrams":diagrams})
        })
    }

    /// Take the answer of the host, if it is the one for this text.
    pub(super) fn receive(&mut self, request: u64, answers: &[(Option<String>, String)]) -> bool {
        if self.request != request {
            return false;
        }
        self.ready = true;
        let mut shelf = self.shelf.lock().unwrap_or_else(PoisonError::into_inner);
        shelf.clear();
        for (wanted, (tree, problem)) in self.asked.drain(..).zip(answers) {
            let tree = tree.as_deref().map(serde_json::from_str);
            let state = match tree {
                Some(Ok(tree)) => State::Read(Arc::new(Formula {
                    tree,
                    drawn: Mutex::new(None),
                })),
                // It is nested too deeply.
                Some(Err(error)) => State::Wrong(error.to_string().into()),
                None => State::Wrong(problem.clone().into()),
            };
            shelf.insert(wanted, state);
        }
        true
    }

    /// Take the diagrams that came with an answer. They are pictures later.
    pub(super) fn receive_diagrams(&self, answers: Vec<Diagram>, cx: &App) -> Task<()> {
        self.diagrams.receive(answers, cx)
    }

    /// Whether the host has answered.
    pub(super) fn is_read(&self) -> bool {
        self.ready
    }

    /// What a text needs to show them.
    pub(super) fn extensions(&self, owner: WeakEntity<Workbench>) -> MarkdownExtensions {
        let find = |shelf: &Shelf, node: &MarkdownNode| {
            let wanted = node.data::<Wanted>()?.clone();
            let shelf = shelf.lock().unwrap_or_else(PoisonError::into_inner);
            let state = shelf.get(&wanted).cloned();
            Some((wanted, state))
        };
        let (inline, block) = (self.shelf.clone(), self.shelf.clone());
        MarkdownExtensions::default()
            .plugin(Inline(Box::new(move |node| find(&inline, node))))
            .block_parser(source::parse_block)
            .block_parser(diagrams::parse)
            .block_renderer(diagrams::BLOCK, self.diagrams.renderer(owner))
            .block_renderer(source::BLOCK, move |node, w, cx| {
                match find(&block, node) {
                    Some((_, Some(State::Read(formula)))) => large(node, &formula, w, cx),
                    Some((wanted, Some(State::Wrong(problem)))) => {
                        mistake(node, &wanted, problem, cx).into_any_element()
                    }
                    // The host is still reading it.
                    _ => div().h(px(24.)).into_any_element(),
                }
            })
    }

    #[cfg(feature = "smoke")]
    pub(super) fn counts(&self) -> (usize, usize) {
        let shelf = self.shelf.lock().unwrap();
        let read = |state: &&State| matches!(state, State::Read(_));
        let good = shelf.values().filter(read).count();
        (good, shelf.len() - good)
    }

    #[cfg(feature = "smoke")]
    pub(super) fn diagram_counts(&self) -> (usize, usize) {
        self.diagrams.counts()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn diagram_images(&self) -> Vec<usize> {
        self.diagrams.images()
    }
}

/// A formula in a line of its own, in the middle of the page. The numbers are
/// at the right edge.
fn large(node: &MarkdownNode, formula: &Formula, w: &mut Window, cx: &mut App) -> AnyElement {
    let style = w.text_style();
    let size = style.font_size.to_pixels(w.rem_size());
    let drawing = formula.drawing(true, &style, size, w, cx);
    let (up, down) = drawing.extent();
    let tag = drawing.tag_width();
    let gap = if tag > 0. { 24. } else { 0. };
    let least = drawing.body.width + 2. * (tag + gap);
    let id = node.source_range().map_or(0, |range| range.start);
    let page = canvas(
        |_, _, _| {},
        move |area, _, w, cx| {
            let free = f32::from(area.size.width) - drawing.body.width;
            let start = area.origin + point(px(free.max(0.) / 2.), px(up));
            drawing.body.paint(start, w, cx);
            for (y, tag) in &drawing.tags {
                let start = area.origin + point(area.size.width - px(tag.width), px(up + y));
                tag.paint(start, w, cx);
            }
        },
    );
    div()
        .id(("formula", id))
        .named(Role::Math, SharedString::from(node.as_text().to_owned()))
        .w_full()
        .overflow_x_scroll()
        .py(px(4.))
        .child(page.w_full().min_w(px(least)).h(px(up + down)))
        .into_any_element()
}

type Find = dyn Fn(&MarkdownNode) -> Option<(Wanted, Option<State>)> + Send + Sync;

/// Formulas inside of a line.
struct Inline(Box<Find>);

impl MarkdownPlugin for Inline {
    fn name(&self) -> &str {
        source::INLINE
    }

    fn parse(
        &self,
        node: &markdown::mdast::Node,
        cx: &MarkdownParseContext,
    ) -> Option<MarkdownNode> {
        source::parse_inline(node, cx)
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        w: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let (wanted, state) = (self.0)(node)?;
        let formula = match state? {
            State::Read(formula) => formula,
            State::Wrong(problem) => {
                return Some(InlineElement::new(mistake(node, &wanted, problem, cx)));
            }
        };
        let style = context.text_style();
        let drawing = formula.drawing(wanted.display, style, context.font_size(), w, cx);
        let (up, down) = drawing.extent();
        let (up, down) = (up.max(1.), down.max(1.));
        let width = px(drawing.body.width.max(1.));
        let paint = move |area: gpui::Bounds<Pixels>, _, w: &mut Window, cx: &mut App| {
            let start = area.origin + point(px(0.), px(up));
            drawing.body.paint(start, w, cx);
        };
        let element = canvas(|_, _, _| {}, paint).w(width).h(px(up + down));
        Some(InlineElement::new(element).with_baseline(px(up)))
    }
}

impl Workbench {
    pub(super) fn receive_formulas(
        &mut self,
        request: u64,
        answers: &[(Option<String>, String)],
        diagrams: Vec<Diagram>,
        cx: &mut Context<Self>,
    ) {
        let mut books = self.tabs.iter_mut().filter_map(Tab::book_mut);
        let taken = books.find_map(|book| book.receive_formulas(request, answers));
        let Some((formulas, view)) = taken else {
            return;
        };
        let show = move |cx: &mut Context<Self>| {
            if let Some(view) = &view {
                view.update(cx, |_, cx| cx.notify());
            }
            cx.notify();
        };
        show(cx);
        if diagrams.is_empty() {
            return;
        }
        let draw = formulas.receive_diagrams(diagrams, cx);
        cx.spawn(async move |this, cx| {
            draw.await;
            let _ = this.update(cx, |_, cx| show(cx));
        })
        .detach();
    }
}
