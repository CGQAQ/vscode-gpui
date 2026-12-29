//! The outputs of a cell, and what the menu of an output does.
use super::*;
use crate::workbench::view::{
    roles::{Spoken, said, words},
    tool_button,
};
use base64::prelude::*;
use gpui::{
    Div, HighlightStyle, InteractiveText, MouseButton, Role, Stateful, StyledText, UnderlineStyle,
    combine_highlights, div, px, rgb,
};
use gpui_kit::component::text::RenderedText;
use options::Options;
use parts::row;
use preview::{Output, Part};
use renderer::Live;
use std::fs;
use text::{Printed, Shown, Wish};

const COPY: &str = "notebook.cellOutput.copy";
pub(super) const OPEN: &str = "notebook.cellOutput.openInTextEditor";
const SAVE: &str = "notebook.cellOutput.saveImage";
pub(super) const PICK: &str = "notebook.output.pickMimetype";
const ORDER: &str = "notebook.saveMimeTypeOrder";
const ELLIPSIS: char = '\u{ea7c}';
/// The space beside an output for its button.
const MARGIN: f32 = 26.;

/// An output from the host, for the clipboard, an editor or a file.
pub(super) struct Data {
    pub text: Option<String>,
    pub mime: Option<String>,
    pub data: String,
    pub name: Option<String>,
}

/// How the outputs of a notebook look.
pub(super) struct Face<'a> {
    pub options: &'a Options,
    pub printed: &'a fonts::Text,
    pub markup: &'a fonts::Text,
    pub find: Option<find::Finder<'a>>,
    /// The color of a selection, if all outputs of a cell are selected.
    pub all: Option<gpui::Hsla>,
    /// The space that a cell has.
    pub width: f32,
    pub keys: Option<parts::Keys<'a>>,
}

/// The text that an output shows.
pub(super) enum Words {
    Printed(std::rc::Rc<Shown>),
    Rich(SharedString),
    /// With formulas.
    Formatted(RenderedText),
}

impl Words {
    pub(super) fn text(&self) -> &str {
        match self {
            Self::Printed(shown) => &shown.text,
            Self::Rich(text) => text,
            Self::Formatted(text) => text.as_str(),
        }
    }

    /// The same for others, who can keep it.
    pub(super) fn shared(&self) -> SharedString {
        match self {
            Self::Printed(shown) => shown.text.clone(),
            Self::Rich(text) => text.clone(),
            Self::Formatted(text) => text.as_str().to_owned().into(),
        }
    }

    /// Whether both are the same text, not only equal ones.
    pub(super) fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Printed(a), Self::Printed(b)) => std::rc::Rc::ptr_eq(a, b),
            (Self::Rich(a), Self::Rich(b)) => find::is_same(a, b),
            (Self::Formatted(a), Self::Formatted(b)) => a == b,
            _ => false,
        }
    }
}

fn wish(options: &Options, scrolls: bool) -> Wish {
    Wish {
        lines: options.text_lines,
        scrolls,
        files: options.links_files,
        web: false,
    }
}

/// The stack below the message of a short error.
const DETAILS: Wish = Wish {
    lines: 1000,
    scrolls: false,
    files: false,
    web: false,
};

/// An output and its place in a cell.
#[derive(Clone)]
struct Place {
    handle: u64,
    index: usize,
}

impl Place {
    fn id(&self, name: &str) -> SharedString {
        format!("{name}-{}-{}", self.handle, self.index).into()
    }
}

impl Part {
    /// What a screen reader says before it reads the output.
    fn spoken(&self, index: usize) -> String {
        let kind = match &self.output {
            Output::Error(..) => "error",
            Output::Page(page) if !page.is_picture() => "web page",
            _ if self.is_picture() => "picture",
            _ => "",
        };
        words([&*format!("Output {}", index + 1), kind])
    }

    /// Its type, if it is a picture or a web page.
    pub(super) fn mime(&self) -> &str {
        match &self.output {
            Output::Raster(_) => "image/png",
            Output::Page(page) => &page.mime,
            _ => "",
        }
    }

    pub(super) fn is_picture(&self) -> bool {
        match &self.output {
            Output::Raster(_) => true,
            Output::Page(page) => page.is_picture(),
            _ => false,
        }
    }

    /// The text that is on the page. Pictures and web pages have none that can
    /// be searched here.
    pub(super) fn words(&self, options: &Options, scrolls: bool, cx: &mut App) -> Option<Words> {
        if let Some(state) = self.with_formulas(cx) {
            return Some(Words::Formatted(state.read(cx).rendered_text()));
        }
        let wish = wish(options, self.scrolls.unwrap_or(scrolls));
        let shown = match &self.output {
            Output::Error(header, stack) if options.short_errors && !header.is_empty() => {
                self.open.then(|| stack.shown(DETAILS))?
            }
            Output::Text(text) | Output::Error(_, text) => text.shown(wish),
            Output::Markdown(text) => return Some(Words::Rich(text.text())),
            Output::Page(page) => match page.live {
                Live::Crowded | Live::Failed => page.text.shown(wish),
                _ => return None,
            },
            Output::Raster(_) => return None,
        };
        Some(Words::Printed(shown))
    }
}

// Where links are, for workflows.
#[cfg(feature = "smoke")]
thread_local! {
    static LINKS: std::cell::RefCell<BTreeMap<SharedString, gpui::Bounds<gpui::Pixels>>> =
        Default::default();
}

fn link(id: SharedString, label: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    #[cfg(feature = "smoke")]
    let mark = {
        let id = id.clone();
        let mark = move |at, _: &mut Window, _: &mut App| {
            LINKS.with_borrow_mut(|links| _ = links.insert(id, at));
        };
        gpui::canvas(mark, |_, _, _, _| {}).absolute().inset_0()
    };
    let link = div();
    #[cfg(feature = "smoke")]
    let link = link.relative().child(mark);
    let label = label.into();
    link.id(id)
        .cursor_pointer()
        .text_color(rgb(crate::theme::palette(cx).link))
        .link(label.clone(), cx)
        .child(label)
}

/// A link that opens all of an output in an editor.
fn opens(line: Stateful<Div>, place: &Place, cx: &mut Context<Workbench>) -> Stateful<Div> {
    let place = place.clone();
    line.on_click(cx.listener(move |app, _, _, cx| {
        cx.stop_propagation();
        app.pick_output(place.handle, place.index, cx);
        app.ask_for_output("open");
    }))
}

/// Mark what a search has found in an output. Returns also where the current
/// match starts.
fn found(
    styles: Vec<(std::ops::Range<usize>, HighlightStyle)>,
    place: &Place,
    face: &Face,
    cx: &App,
) -> (Vec<(std::ops::Range<usize>, HighlightStyle)>, Option<usize>) {
    let area = find::Area::Output(place.index);
    let find = face.find.map(|find| find.marks(place.handle, area));
    let Some(marks) = find.filter(|marks| !marks.is_empty()) else {
        return (styles, None);
    };
    let current = marks.iter().find(|(_, is_current)| *is_current);
    let current = current.map(|(range, _)| range.start);
    let marks = marks.into_iter();
    let marks = marks.map(|(range, is_current)| (range, find::mark(is_current, cx)));
    (combine_highlights(styles, marks).collect(), current)
}

/// The text is selected with the other outputs.
fn selected(
    styles: Vec<(std::ops::Range<usize>, HighlightStyle)>,
    end: usize,
    face: &Face,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let Some(color) = face.all else {
        return styles;
    };
    let mark = HighlightStyle {
        background_color: Some(color),
        ..Default::default()
    };
    combine_highlights(styles, [(0..end, mark)]).collect()
}

/// Tell the search where the current match is. This comes after its text.
fn marks_match(text: gpui::TextLayout, at: usize, face: &Face) -> impl IntoElement + use<> {
    let seek = face.find.map(|find| find.seek().clone());
    let line = px(face.printed.line);
    let mark = move |_, _: &mut Window, _: &mut App| {
        if let (Some(seek), Some(at)) = (&seek, text.position_for_index(at)) {
            seek.at(gpui::Bounds::new(at, gpui::size(px(1.), line)));
        }
    };
    gpui::canvas(mark, |_, _, _, _| {}).absolute().size_0()
}

fn linked(color: u32) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(color).into()),
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// A click on a link opens what it leads to.
fn with_links(
    text: StyledText,
    links: &super::links::Links,
    place: &Place,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    if links.is_empty() {
        return text.into_any_element();
    }
    let (ranges, targets): (Vec<_>, Vec<_>) = links.iter().cloned().unzip();
    let app = cx.weak_entity();
    #[cfg(feature = "smoke")]
    let mark = {
        let layout = text.layout().clone();
        let ids = ranges.iter().enumerate().map(|(link, range)| {
            let id = place.id(&format!("link {link}"));
            (id, range.start.midpoint(range.end))
        });
        let ids: Vec<_> = ids.collect();
        let mark = move |_, _: &mut Window, _: &mut App| {
            for (id, at) in ids {
                if let Some(at) = layout.position_for_index(at) {
                    let place = gpui::Bounds::new(at, gpui::size(px(1.), layout.line_height()));
                    LINKS.with_borrow_mut(|links| _ = links.insert(id, place));
                }
            }
        };
        gpui::canvas(mark, |_, _, _, _| {}).absolute().size_0()
    };
    let text = InteractiveText::new(place.id("linked"), text).on_click(ranges, move |at, w, cx| {
        let _ = app.update(cx, |app, cx| app.open_target(&targets[at], w, cx));
    });
    #[cfg(feature = "smoke")]
    let text = div().child(text).child(mark);
    text.into_any_element()
}

/// Text with its colors and links.
fn lines(
    shown: &std::rc::Rc<Shown>,
    place: &Place,
    face: &Face,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let palette = crate::theme::palette(cx);
    let colors = ansi::Colors {
        text: palette.text,
        back: palette.editor,
        theme: cx.global::<crate::theme::Active>().terminal,
    };
    let styles = shown.styles.iter();
    let styles = styles.map(|(range, style)| (range.clone(), style.resolve(&colors)));
    let marks = shown.links.iter();
    let marks = marks.map(|(range, _)| (range.clone(), linked(palette.link)));
    let styles = combine_highlights(styles, marks).collect::<Vec<_>>();
    let (styles, current) = found(styles, place, face, cx);
    let styles = selected(styles, shown.text.len(), face);
    let text = StyledText::new(shown.text.clone()).with_highlights(styles);
    let mark = current.map(|at| marks_match(text.layout().clone(), at, face));
    // A text with links tells a screen reader about itself.
    let plain = shown.links.is_empty();
    let text = with_links(text, &shown.links, place, cx);
    let lines = (face.printed.clone())
        .style(div().id(place.id("printed")))
        .when(plain, |s| {
            s.role(Role::Label).aria_value(shown.text.clone())
        })
        .child(text)
        .children(mark);
    if face.options.wraps {
        return lines;
    }
    lines
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .whitespace_nowrap()
}

/// Text that a cell printed, with the ways to see all of it if it is long.
fn printed(
    text: &Printed,
    part: &Part,
    place: &Place,
    face: &Face,
    scrolls: bool,
    cx: &mut Context<Workbench>,
) -> Div {
    let shown = text.shown(wish(face.options, scrolls));
    let text = lines(&shown, place, face, cx);
    if scrolls {
        let most = face.printed.line * face.options.text_lines as f32 + 2.;
        let has_more = shown.late || part.cut;
        let more = has_more.then(|| {
            let line = opens(link(place.id("late"), "...", cx), place, cx);
            let line = parts::by_key(face.keys, place.id("late"), line, cx);
            line.tooltip(|w, cx| Tooltip::new("Open full output in text editor").build(w, cx))
                .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
        });
        let area = div()
            .id(place.id("scrolled"))
            .max_h(px(most))
            .overflow_y_scroll()
            .track_scroll(&part.scroll)
            .children(more)
            .child(text);
        return div().child(area);
    }
    let column = div().child(text);
    if !shown.cut && !part.cut {
        return column;
    }
    let dim = crate::theme::palette(cx).dim;
    let scroll = parts::runs(
        link(place.id("scroll"), "scrollable element", cx),
        "notebook.cell.toggleOutputScrolling",
        Some(place.handle),
        cx,
    );
    let adjust = link(place.id("adjust"), "settings", cx).on_click(cx.listener(|app, _, w, cx| {
        cx.stop_propagation();
        app.show_settings(Some("notebook.output"), w, cx);
    }));
    let whole = opens(link(place.id("whole"), "text editor", cx), place, cx);
    let by_key = |name, link, cx: &App| parts::by_key(face.keys, place.id(name), link, cx);
    column.child(
        row()
            .flex_wrap()
            .gap_x(px(4.))
            .py(px(4.))
            .text_size(px(12.))
            .text_color(rgb(dim))
            .child("Output is truncated. View as a")
            .child(by_key("scroll", scroll, cx))
            .child("or open in a")
            .child(by_key("whole", whole, cx))
            .child("· Adjust cell output")
            .child(by_key("adjust", adjust, cx)),
    )
}

/// A link to extensions that can show outputs of this type.
fn finds_renderer(mime: &str, place: &Place, face: &Face, cx: &mut Context<Workbench>) -> Div {
    let query = format!("@tag:notebookRenderer {mime}");
    let link = link(place.id("renderers"), say("Search Marketplace"), cx);
    let link = link.on_click(cx.listener(move |app, _, w, cx| {
        cx.stop_propagation();
        app.search_for_extensions(&query, w, cx);
    }));
    let link = parts::by_key(face.keys, place.id("renderers"), link, cx);
    row().py(px(4.)).text_size(px(12.)).child(link)
}

/// The name and message of an error, and its stack on request.
fn short_error(
    (header, stack): (&SharedString, &Printed),
    part: &Part,
    place: &Place,
    face: &Face,
    cx: &mut Context<Workbench>,
) -> Div {
    let origin = stack.origin().map(|(label, target)| {
        let link = link(place.id("origin"), label, cx);
        let link = link.on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            app.open_target(&target, w, cx);
        }));
        parts::by_key(face.keys, place.id("origin"), link, cx)
    });
    let label = if part.open {
        "Hide Details"
    } else {
        "Show Details"
    };
    let toggle = place.clone();
    let details =
        link(place.id("details"), label, cx).on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            if let Some(part) = app.part_mut(toggle.handle, toggle.index) {
                part.open = !part.open;
                cx.notify();
            }
        }));
    let details = parts::by_key(face.keys, place.id("details"), details, cx);
    let font = face.printed.clone();
    let head = font.style(row()).flex_wrap().gap_x(px(12.));
    div()
        .child(head.children(origin).child(said(header.clone())))
        .child(row().py(px(4.)).text_size(px(12.)).child(details))
        .when(part.open, |column| {
            column.child(lines(&stack.shown(DETAILS), place, face, cx))
        })
}

/// Remember where a page is, also below the end of the screen.
fn marks_place(page: &renderer::Page) -> impl IntoElement + use<> {
    let place = page.place.clone();
    gpui::canvas(move |at, _, _| place.set(Some(at)), |_, _, _, _| {})
        .absolute()
        .inset_0()
}

fn output(
    part: &Part,
    place: &Place,
    face: &Face,
    scrolls: bool,
    cx: &mut Context<Workbench>,
) -> Div {
    let scrolls = part.scrolls.unwrap_or(scrolls);
    if let Some(state) = part.with_formulas(cx) {
        // It gets no pictures, like all outputs.
        let text = parts::formatted(&state, &Default::default(), &part.formulas, face.find, cx);
        let mark = face.all.map(|color| {
            let mark = div().absolute().inset_0();
            mark.bg(color.opacity(0.5))
        });
        let text = face.markup.clone().style(div()).child(text);
        return div().relative().child(text).children(mark);
    }
    match &part.output {
        Output::Text(text) => {
            let search = part.lacks.as_ref();
            let search = search.map(|mime| finds_renderer(mime, place, face, cx));
            printed(text, part, place, face, scrolls, cx).children(search)
        }
        Output::Error(header, stack) if face.options.short_errors && !header.is_empty() => {
            short_error((header, stack), part, place, face, cx)
        }
        Output::Error(_, stack) => printed(stack, part, place, face, scrolls, cx),
        Output::Markdown(text) => {
            let text_links = text.links();
            let mut runs = text.runs().to_vec();
            // Only code has a background.
            for (_, style) in runs
                .iter_mut()
                .filter(|run| run.1.background_color.is_some())
            {
                let colors = theme::palette(cx);
                let front = theme::named(cx, "textPreformat.foreground", colors.editor);
                style.color = Some(rgb(front).into());
                style.background_color = Some(theme::line(cx, "textPreformat.background").into());
            }
            let color = theme::palette(cx).link;
            let marks = text.links().iter();
            let marks = marks.map(|(range, _)| (range.clone(), linked(color)));
            let runs: Vec<_> = combine_highlights(runs, marks).collect();
            let (styles, current) = found(runs, place, face, cx);
            let shown = text.text();
            let styles = selected(styles, shown.len(), face);
            let text = StyledText::new(shown.clone()).with_highlights(styles);
            let mark = current.map(|at| marks_match(text.layout().clone(), at, face));
            let markup = div().id(place.id("markup"));
            // A text with links tells a screen reader about itself.
            let markup = match text_links.is_empty() {
                true => markup.role(Role::Label).aria_value(shown),
                false => markup,
            };
            let text = (face.markup.clone().style(markup))
                .child(with_links(text, text_links, place, cx))
                .children(mark);
            div().child(text)
        }
        Output::Raster(raster) => {
            let scale = ((face.width - MARGIN) / raster.width).clamp(0.01, 1.);
            let (width, height) = (px(raster.width * scale), px(raster.height * scale));
            let mark = face.all.map(|color| {
                let mark = div().absolute().top_0().left_0().w(width).h(height);
                mark.bg(color.opacity(0.5))
            });
            div()
                .relative()
                .child(gpui::img(raster.image.clone()).w(width).h(height))
                .children(mark)
        }
        Output::Page(page) => {
            let area = div().relative().w_full().child(marks_place(page));
            match &page.live {
                Live::Shown(browser) => {
                    #[cfg(windows)]
                    let content = browser.panel.inset_element();
                    #[cfg(not(windows))]
                    let content = browser.panel.element();
                    area.h(px(page.height)).overflow_hidden().child(content)
                }
                Live::Waiting => area.h(px(page.height)),
                Live::Crowded | Live::Failed => {
                    area.child(printed(&page.text, part, place, face, scrolls, cx))
                }
            }
        }
    }
}

/// An output outside of a notebook: no buttons, and web pages as text.
pub(super) fn still(
    part: &Part,
    (handle, index): (u64, usize),
    face: &Face,
    cx: &mut Context<Workbench>,
) -> Div {
    let place = Place { handle, index };
    let text = match &part.output {
        Output::Text(text) | Output::Error(_, text) => text,
        Output::Page(page) => &page.text,
        Output::Markdown(_) | Output::Raster(_) => return output(part, &place, face, false, cx),
    };
    let shown = text.shown(Wish {
        files: false,
        web: true,
        ..wish(face.options, false)
    });
    let dim = crate::theme::palette(cx).dim;
    let note = (shown.cut || part.cut).then(|| {
        let note = div().text_size(px(12.)).text_color(rgb(dim));
        note.child("Output is truncated.")
    });
    div().child(lines(&shown, &place, face, cx)).children(note)
}

/// All outputs of a cell, one below the other.
pub(super) fn area(cell: &Cell, face: &Face, cx: &mut Context<Workbench>) -> Div {
    let handle = cell.handle;
    let color = crate::theme::palette(cx).text;
    let scrolls = cell.look.is_scrolling(face.options);
    let rows = cell.rendered.iter().enumerate().map(|(index, part)| {
        let place = Place { handle, index };
        let group = place.id("output");
        if part.hides(index) {
            // A page has to be there to tell when it has something to show.
            let page = matches!(part.output, Output::Page(_));
            let page = page.then(|| output(part, &place, face, scrolls, cx));
            return div().id(group).pl(px(MARGIN)).children(page);
        }
        let button = face.options.output_button.then(|| {
            let glyph = gpui::svg()
                .data(icons::drawn(ELLIPSIS))
                .size(px(16.))
                .text_color(rgb(color));
            let button = tool_button(place.id("output-menu"), "More Actions...", cx)
                .child(glyph)
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.cell_output_menu(handle, index, w, cx);
                }));
            let id = place.id("output-menu");
            let button = parts::by_key(face.keys, &id, button, cx);
            let corner = div().absolute().left_0().top_0();
            // What isn't drawn gets no keyboard.
            match face.keys {
                Some(keys) => (corner.opacity(if keys.at(&id) { 1. } else { 0. }))
                    .group_hover(group.clone(), |s| s.opacity(1.)),
                None => (corner.invisible()).group_hover(group.clone(), |s| s.visible()),
            }
            .child(button)
        });
        div()
            .id(group.clone())
            .named(Role::Group, part.spoken(index))
            .group(group)
            .relative()
            .pl(px(MARGIN))
            .py(px(4.))
            .when(part.forced, |s| s.min_h(px(face.printed.line + 8.)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, w, cx| {
                    app.pick_output(handle, index, cx);
                    app.touch_output(handle, cx);
                    app.touch_list(w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.cell_output_menu(handle, index, w, cx);
                }),
            )
            .children(button)
            .child(output(part, &place, face, scrolls, cx))
    });
    div()
        .key_context("NotebookOutput")
        .py(px(5.))
        .text_color(rgb(color))
        .children(rows)
}

impl Workbench {
    fn part_mut(&mut self, handle: u64, index: usize) -> Option<&mut Part> {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return None;
        };
        let cell = book.cells.iter_mut().find(|cell| cell.handle == handle)?;
        cell.rendered.get_mut(index)
    }

    /// The next command is for this output.
    fn pick_output(&mut self, handle: u64, index: usize, cx: &mut Context<Self>) {
        let id = self.part_mut(handle, index).map(|part| part.id.clone());
        if let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) {
            book.select_outputs(None);
            book.picked = id.map(|id| (handle, id));
            cx.notify();
        }
    }

    fn cell_output_menu(
        &mut self,
        handle: u64,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_output(handle, index, cx);
        self.touch_output(handle, cx);
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let cell = book.cells.iter().find(|cell| cell.handle == handle);
        if let Some(items) = cell.and_then(|cell| self.output_items(book, cell, index)) {
            self.open_menu("cell-output", items.build(), w, cx);
        }
    }

    /// The output that a command is for: the one that was clicked last in the
    /// selected cell, or the first one that fits.
    fn wanted_output(&self, fits: impl Fn(&Part) -> bool) -> Option<(&Notebook, &Cell, &Part)> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        let cell = book.cells.get(book.selection.focus)?;
        let picked = book.picked.as_ref().filter(|(at, _)| *at == cell.handle);
        let is_picked = |part: &&Part| picked.is_some_and(|(_, id)| *id == part.id);
        let mut parts = cell.rendered.iter().filter(|part| fits(part));
        let part = parts.clone().find(is_picked).or_else(|| parts.next())?;
        Some((book, cell, part))
    }

    pub(super) fn ask_for_output(&mut self, action: &str) {
        let fits = |part: &Part| match action {
            "save" => part.is_picture(),
            "pick" => part.choices,
            _ => true,
        };
        let Some((book, cell, part)) = self.wanted_output(fits) else {
            return;
        };
        let mut event = json!({"type":"notebook", "op":"output", "id":book.id,
            "view":book.view, "handle":cell.handle, "action":action});
        if !part.id.is_empty() {
            event["output"] = json!(part.id);
        }
        self.send(event);
    }

    /// Run a command of outputs. Other commands are for cells.
    pub(super) fn cell_output_command(&mut self, command: &str) -> bool {
        match command {
            COPY => self.ask_for_output("copy"),
            OPEN => self.ask_for_output("open"),
            SAVE => self.ask_for_output("save"),
            PICK => self.ask_for_output("pick"),
            output_preview::OPEN => self.ask_for_output("preview"),
            ORDER => self.send(json!({"type":"notebook", "op":"saveOrder"})),
            _ => return false,
        }
        true
    }

    /// The host sent what a command asked for.
    pub(super) fn take_output(
        &mut self,
        ix: usize,
        action: &str,
        output: Data,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bytes = || BASE64_STANDARD.decode(&output.data).ok();
        match (action, output.text, output.name) {
            ("copy" | "copyAll", Some(text), _) => self.copy_text(text, cx),
            ("copy" | "copyAll", None, _) => {
                let format = match output.mime.as_deref() {
                    Some("image/jpeg") => gpui::ImageFormat::Jpeg,
                    _ => gpui::ImageFormat::Png,
                };
                if let Some(bytes) = bytes() {
                    let image = gpui::Image::from_bytes(format, bytes);
                    clipboard::put(gpui::ClipboardItem::new_image(&image), cx);
                }
            }
            ("open", Some(text), _) => self.open_output(text, w, cx),
            ("save", _, Some(name)) => {
                let Some(bytes) = bytes() else { return };
                let folder = match &self.tabs[ix] {
                    Tab::Notebook(book) => book.path.as_deref().and_then(Path::parent),
                    _ => None,
                };
                let folder = folder.unwrap_or(&self.workspace.root).to_owned();
                let ask = file_dialogs::Ask::new(file_dialogs::Kind::Save, folder).name(&name);
                let prompt = self.ask_path(ask, w, cx);
                cx.spawn_in(w, async move |this, cx| {
                    if let Some(path) = prompt.await {
                        let _ = this.update(cx, |app, cx| app.write_picture(&path, &bytes, cx));
                    }
                })
                .detach();
            }
            _ => {}
        }
    }

    pub(in crate::workbench) fn write_picture(
        &mut self,
        path: &Path,
        bytes: &[u8],
        cx: &mut Context<Self>,
    ) {
        match fs::write(path, bytes) {
            Ok(()) => self.workspace.refresh(),
            Err(err) => self.message("error", format!("Cannot save {}. {err}", name(path)), cx),
        }
        cx.notify();
    }

    /// Show an output in a new file.
    fn open_output(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        self.untitled += 1;
        let format = self.settings.default_encoding(None);
        let saved = document::FileContents::from_disk(text, format.encoding, None);
        let ix = self.add_doc(None, saved, w, cx);
        self.place_tab(ix, Default::default(), w, cx);
    }
}

#[cfg(feature = "smoke")]
impl Workbench {
    /// As a click on a link in a Markdown cell of the notebook in front.
    pub fn click_link(&mut self, link: &str, w: &mut Window, cx: &mut Context<Self>) {
        let target = super::links::read(link).unwrap();
        self.open_target(&target, w, cx);
    }

    /// As a click on the name of a file in an output of the notebook in front.
    pub fn click_file(&mut self, name: &str, line: u32, w: &mut Window, cx: &mut Context<Self>) {
        let target = super::links::Target::File(name.to_owned(), Some((line, 1)));
        self.open_target(&target, w, cx);
    }

    /// As a click on an output of the notebook in front.
    pub fn click_output(&mut self, index: usize, output: usize, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            panic!("No notebook is in front");
        };
        let handle = book.cells[index].handle;
        self.pick_output(handle, output, cx);
        self.touch_output(handle, cx);
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// What the outputs of a cell show.
    pub fn parts_of(&self, index: usize, app: &Workbench) -> Vec<String> {
        let options = (app.settings).notebook(self.path.as_deref(), &self.view_type);
        let cell = &self.cells[index];
        let scrolls = cell.look.is_scrolling(&options);
        let parts = cell.rendered.iter().map(|part| {
            let printed = |text: &Printed| {
                let shown = text.shown(wish(&options, scrolls));
                let mark = match () {
                    _ if scrolls => "scrolls ",
                    _ if shown.cut => "cut ",
                    _ => "",
                };
                (mark, shown.text.clone())
            };
            let text = match &part.output {
                Output::Text(text) => {
                    let (mark, text) = printed(text);
                    format!("{mark}text: {text}")
                }
                Output::Error(_, stack) => format!("error: {}", printed(stack).1),
                Output::Markdown(_) => "markdown".into(),
                Output::Raster(raster) => format!("picture {}x{}", raster.width, raster.height),
                Output::Page(page) => {
                    let live = match &page.live {
                        Live::Shown(_) => "shown",
                        Live::Waiting => "waits",
                        Live::Crowded => "crowded",
                        Live::Failed => "failed",
                    };
                    format!("page {} {live} {}", page.mime, page.height)
                }
            };
            let choices = if part.choices { ", choices" } else { "" };
            text + choices
        });
        parts.collect()
    }

    pub fn output_menu(&self, index: usize, output: usize, app: &Workbench) -> Vec<String> {
        let items = app.output_items(self, &self.cells[index], output);
        items.unwrap().titles()
    }

    /// Where a link of the first output of a cell is.
    pub fn link_of(&self, name: &str, index: usize) -> Option<gpui::Bounds<gpui::Pixels>> {
        let handle = self.cells[index].handle;
        let id = Place { handle, index: 0 }.id(name);
        LINKS.with_borrow_mut(|links| links.remove(&id))
    }

    pub fn roll(&self, by: f32) {
        let offset = self.scroll.offset();
        self.scroll
            .set_offset(gpui::point(offset.x, offset.y - px(by)));
    }

    /// The numbers of the last runs.
    pub fn counts(&self) -> Vec<String> {
        let counts = self.cells.iter().map(|cell| cell.count(&self.kernel));
        counts.map(Option::unwrap_or_default).collect()
    }

    pub fn has_pictures(&self, index: usize) -> bool {
        self.cells[index].pictures.is_loaded()
    }
}
