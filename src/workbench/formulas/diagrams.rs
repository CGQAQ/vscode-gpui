//! Diagrams in Markdown. The extension host draws them, and the window shows
//! the drawings as pictures.
use super::*;
use crate::host::Diagram;
use crate::workbench::view::{self, roles};
use gpui::{
    ClipboardItem, RenderImage, SMOOTH_SVG_SCALE_FACTOR, SvgRenderer, Task, WeakEntity, img, svg,
};
use markdown::mdast::Node;
use std::{collections::BTreeMap, sync::atomic::AtomicUsize};

pub(super) const BLOCK: &str = "diagram-block";

const OPEN: (&str, &str) = ("_mermaid-markdown.openInEditor", "Open Diagram in Editor");
const COPY: &str = "Copy Diagram Source";
const OPEN_ICON: char = '\u{eb28}';
const COPY_ICON: char = '\u{ebcc}';
/// The settings that drawings follow.
const SETTINGS: [&str; 3] = [
    "markdown-mermaid.darkModeTheme",
    "markdown-mermaid.lightModeTheme",
    "markdown-mermaid.maxTextSize",
];

/// The colors of the theme that can be in a drawing.
const COLORS: [&str; 26] = [
    "chart.guide",
    "chart.line",
    "charts.blue",
    "charts.foreground",
    "charts.green",
    "charts.lines",
    "charts.orange",
    "charts.purple",
    "charts.red",
    "charts.yellow",
    "editor.background",
    "editor.foreground",
    "editorError.background",
    "editorError.foreground",
    "editorWidget.background",
    "editorWidget.border",
    "focusBorder",
    "foreground",
    "input.background",
    "input.border",
    "input.foreground",
    "inputValidation.errorBackground",
    "textBlockQuote.background",
    "textBlockQuote.border",
    "textLink.foreground",
    "widget.border",
];

/// What drawings depend on beside their text.
pub(in crate::workbench) struct Look(Value);

pub(in crate::workbench) fn look(settings: &settings::Settings, zoom: i8, cx: &App) -> Look {
    let text = settings.markup_font(settings.metrics(None, "", zoom), cx);
    let own = SETTINGS.iter().map(|name| (*name, settings.get(name, "")));
    let own: BTreeMap<_, _> = own.collect();
    let surface = theme::palette(cx).editor;
    let color = |name: &&'static str| {
        let color = theme::named_color(cx, name, surface)?;
        Some((*name, format!("#{color:06x}")))
    };
    let colors: BTreeMap<_, _> = COLORS.iter().filter_map(color).collect();
    let dark = !cx.global::<theme::Active>().is_light();
    Look(
        json!({"colors":colors, "dark":dark, "size":text.size, "family":&*text.font.family,
        "settings":own}),
    )
}

/// How many pixels one drawing can have, and all that are in memory.
const PIXELS: f32 = 4_000_000.;
const ALL_PIXELS: usize = 128_000_000;
static USED: AtomicUsize = AtomicUsize::new(0);

/// The pixels of a drawing that is in memory.
struct Charge(usize);

impl Charge {
    fn new(pixels: usize) -> Option<Self> {
        let more = |used| (used + pixels <= ALL_PIXELS).then_some(used + pixels);
        let taken = USED.try_update(Ordering::Relaxed, Ordering::Relaxed, more);
        taken.ok().map(|_| Self(pixels))
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        USED.fetch_sub(self.0, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct Picture {
    image: Arc<RenderImage>,
    name: SharedString,
    width: f32,
    _pixels: Arc<Charge>,
}

#[derive(Clone)]
enum State {
    Drawn(Picture),
    /// Why there is no drawing.
    Wrong(SharedString),
}

fn picture(answer: Diagram, renderer: &SvgRenderer) -> Result<Picture, String> {
    let (svg, name, width, height) = match answer {
        Diagram::Drawn {
            svg,
            name,
            width,
            height,
        } => (svg, name, width, height),
        Diagram::Wrong { problem } => return Err(problem),
    };
    // Sharp on every display, unless it is very large.
    let scale = (PIXELS / (width * height).max(1.)).sqrt().min(2.);
    let pixels = (width * height * scale * scale) as usize;
    let pixels = Charge::new(pixels).ok_or("There are too many large diagrams.")?;
    let image = renderer.render_single_frame(svg.as_bytes(), scale / SMOOTH_SVG_SCALE_FACTOR);
    Ok(Picture {
        image: image.map_err(|error| error.to_string())?,
        name: name.into(),
        width,
        _pixels: Arc::new(pixels),
    })
}

#[derive(Default)]
struct Shelf {
    /// Counts the texts and looks that somebody asked for.
    serial: u64,
    states: HashMap<SharedString, State>,
}

/// The diagrams of one text.
#[derive(Clone, Default)]
pub(super) struct Diagrams {
    asked: Vec<SharedString>,
    look: Value,
    shelf: Arc<Mutex<Shelf>>,
}

impl Diagrams {
    /// Whether they have to be drawn again.
    pub(super) fn is_old(&self, look: &Look) -> bool {
        !self.asked.is_empty() && self.look != look.0
    }

    pub(super) fn is_empty(&self) -> bool {
        self.asked.is_empty()
    }

    /// Take those of a new text. This is what the host needs to draw them.
    pub(super) fn ask(&mut self, wanted: Vec<SharedString>, look: &Look) -> Value {
        self.asked = wanted;
        self.look = look.0.clone();
        let mut shelf = self.shelf.lock().unwrap_or_else(PoisonError::into_inner);
        shelf.serial += 1;
        json!({"texts":self.asked, "look":self.look})
    }

    /// Make pictures of what the host has drawn. Those that are shown stay
    /// until then.
    pub(super) fn receive(&self, answers: Vec<Diagram>, cx: &App) -> Task<()> {
        let (asked, shelf) = (self.asked.clone(), self.shelf.clone());
        let renderer = cx.svg_renderer();
        let lock =
            |shelf: &Mutex<Shelf>| shelf.lock().unwrap_or_else(PoisonError::into_inner).serial;
        let serial = lock(&shelf);
        cx.background_spawn(async move {
            let pairs = asked.into_iter().zip(answers);
            let states = pairs.map(|(text, answer)| {
                let state = match picture(answer, &renderer) {
                    Ok(picture) => State::Drawn(picture),
                    Err(problem) => State::Wrong(problem.into()),
                };
                (text, state)
            });
            let states = states.collect();
            let mut shelf = shelf.lock().unwrap_or_else(PoisonError::into_inner);
            if shelf.serial == serial {
                shelf.states = states;
            }
        })
    }

    /// Draws one of them in a text.
    pub(super) fn renderer(
        &self,
        owner: WeakEntity<Workbench>,
    ) -> impl Fn(&MarkdownNode, &mut Window, &mut App) -> AnyElement + Send + Sync + 'static {
        let shelf = self.shelf.clone();
        move |node, _, cx| {
            let id = node.source_range().map_or(0, |range| range.start);
            let Some(text) = node.data::<SharedString>() else {
                return div().into_any_element();
            };
            let shelf = shelf.lock().unwrap_or_else(PoisonError::into_inner);
            let state = shelf.states.get(text).cloned();
            drop(shelf);
            match state {
                Some(State::Drawn(picture)) => show(id, text, &picture, &owner, cx),
                Some(State::Wrong(problem)) => mistake(id, &problem, cx),
                // The host is still drawing it.
                None => div().h(px(120.)).into_any_element(),
            }
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn counts(&self) -> (usize, usize) {
        let states = &self.shelf.lock().unwrap().states;
        let drawn = |state: &&State| matches!(state, State::Drawn(_));
        let good = states.values().filter(drawn).count();
        (good, states.len() - good)
    }

    /// The names of the pictures, which are other ones in another theme.
    #[cfg(feature = "smoke")]
    pub(super) fn images(&self) -> Vec<usize> {
        let states = &self.shelf.lock().unwrap().states;
        let images = states.values().filter_map(|state| match state {
            State::Drawn(picture) => Some(picture.image.id.0),
            State::Wrong(_) => None,
        });
        images.collect()
    }
}

/// As in the preview, the message stands in place of the diagram.
fn mistake(id: usize, problem: &SharedString, cx: &App) -> AnyElement {
    let color = theme::named(cx, "errorForeground", theme::palette(cx).editor);
    div()
        .id(("diagram-mistake", id))
        .named(Role::Label, format!("Diagram, {problem}"))
        .py(px(4.))
        .text_color(rgb(color))
        .font_family(cx.theme().mono_font_family.clone())
        .child(problem.clone())
        .into_any_element()
}

fn show(
    id: usize,
    text: &SharedString,
    picture: &Picture,
    owner: &WeakEntity<Workbench>,
    cx: &App,
) -> AnyElement {
    let colors = theme::palette(cx);
    let group = SharedString::from(format!("diagram-{id}"));
    let button = |name: &'static str, title: &'static str, glyph: char| {
        let glyph = svg().data(icons::drawn(glyph)).size(px(16.));
        view::tool_button((name, id), title, cx).child(glyph.text_color(rgb(colors.icon)))
    };
    let (owner, source, copied) = (owner.clone(), text.clone(), text.clone());
    let open = button("diagram-open", OPEN.1, OPEN_ICON).on_click(move |_, _, cx| {
        cx.stop_propagation();
        let _ = owner.update(cx, |app, _| app.open_diagram(&source));
    });
    let copy = button("diagram-copy", COPY, COPY_ICON).on_click(move |_, _, cx| {
        cx.stop_propagation();
        clipboard::put(ClipboardItem::new_string(copied.to_string()), cx);
    });
    let buttons = div()
        .flex()
        .absolute()
        .top(px(4.))
        .right(px(4.))
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(6.))
        .bg(rgb(colors.panel))
        .child(open)
        .child(copy)
        .opacity(0.)
        .group_hover(group.clone(), |s| s.opacity(1.));
    let drawing = div()
        .id(("diagram", id))
        .named(Role::Image, roles::words(["Diagram", &*picture.name]))
        .w_full()
        .max_w(px(picture.width))
        .child(img(picture.image.clone()).w_full());
    div()
        .flex()
        .group(group)
        .relative()
        .w_full()
        .justify_center()
        .py(px(4.))
        .child(drawing)
        .child(buttons)
        .into_any_element()
}

impl Workbench {
    /// Show a diagram in a tab of its own.
    pub(in crate::workbench) fn open_diagram(&self, source: &str) {
        self.send(json!({"type":"command", "id":OPEN.0, "args":[{"mermaidSource":source}]}));
    }
}

/// The diagram of a node.
pub(super) fn find(node: &Node) -> Option<SharedString> {
    let Node::Code(code) = node else {
        return None;
    };
    let mut names = code
        .lang
        .iter()
        .flat_map(|name| name.split(|c: char| c != '_' && !c.is_alphanumeric()));
    let is_one = names.any(|name| name.eq_ignore_ascii_case("mermaid"));
    (is_one && !code.value.trim().is_empty()).then(|| code.value.clone().into())
}

pub(super) fn parse(node: &Node, _: &MarkdownParseContext) -> Option<MarkdownNode> {
    let text = find(node)?;
    Some(MarkdownNode::new(BLOCK, text.clone()).text(text))
}
