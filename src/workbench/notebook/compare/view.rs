//! How a comparison of notebooks looks: a bar, and below it a list of cells
//! with their texts and outputs side by side or in one column.
use super::*;
use crate::{
    theme::{self, Marks as _, Palette},
    workbench::view::{
        roles::{self, Spoken as _},
        tool_button,
    },
};
use commands as ids;
use gpui::{AnyElement, Div, Rgba, Role, Stateful, div, px, rgb, rgba, svg};
use gpui_kit::component::scroll::ScrollableElement as _;
use options::Options;
use parts::{row, title};

const MARGIN: f32 = 16.;
const HEADER: f32 = 26.;
const UP: char = '\u{eaa1}';
const DOWN: char = '\u{ea9a}';
const FILE: char = '\u{ea94}';
const TEXT: char = '\u{eae9}';
const MAP: char = '\u{ec05}';
const MORE: char = '\u{ea7c}';
const SPACES: char = '\u{eb7d}';
const REVERT: char = '\u{eae2}';
const RENDER: char = '\u{eabd}';
const UNFOLD: char = '\u{eb73}';
const FOLD: char = '\u{eaf5}';

/// What all rows need.
struct Frame {
    version: u64,
    /// The space for a cell, without its border.
    width: f32,
    colors: Palette,
    inline: bool,
    /// Whether the modified side can change.
    writes: bool,
}

/// A section of a cell as its header needs it.
struct Head {
    row: Row,
    section: Section,
    title: &'static str,
    note: Option<&'static str>,
    is_open: bool,
    changed: bool,
}

fn glyph(code: char, color: u32) -> gpui::Svg {
    svg()
        .data(icons::drawn(code))
        .size(px(16.))
        .flex_shrink_0()
        .text_color(rgb(color))
}

/// The color behind the outputs of a side, the same as behind its lines.
fn tint(side: usize, cx: &App) -> Rgba {
    let kind = ["removed", "inserted"][side];
    let named = |part| theme::ink(cx, &format!("diffEditor.{kind}{part}Background"), 0, 0);
    match named("Line") {
        0 => rgba(named("Text")),
        line => rgba(line),
    }
}

/// A button for a command, for one row if there is one.
fn button(
    id: &'static str,
    code: char,
    (version, at): (u64, Option<Row>),
    on: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let button = tool_button(id, title(id), cx);
    #[cfg(feature = "smoke")]
    let button = button.relative().child(probe::mark(id, at.as_ref()));
    button
        .when(on, |button| button.bg(rgba(colors.accent << 8 | 0x40)))
        .child(glyph(code, colors.text))
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            if let Some(cells) = app.cells_mut(version) {
                cells.current = at.clone().or(cells.current.take());
            }
            app.compared_command(id, version, w, cx);
        }))
}

/// A button that is not for a command.
fn named(
    id: &'static str,
    title: &'static str,
    _at: &Row,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let button = tool_button(id, title, cx);
    #[cfg(feature = "smoke")]
    let button = button.relative().child(probe::mark(id, Some(_at)));
    button
}

impl Workbench {
    /// The cells of a comparison, in place of the lines of its texts.
    pub(in crate::workbench) fn compared_view(
        &self,
        diff: &DiffEditor,
        cells: &Cells,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        self.follow_rules(diff, cells, cx);
        let ruler = self.hides_compared(diff, overview::SETTING);
        let width = width - if ruler { overview::WIDTH } else { 0. };
        cells.sync_rows(!self.hides_compared(diff, ids::HIDE_METADATA), ruler);
        let area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(colors.editor))
            .child(self.compared_bar(diff, cells, colors, cx));
        if cells.shown.is_none() {
            let note = "Reading the notebooks…";
            return area.child(
                div()
                    .p(px(MARGIN))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(note),
            );
        }
        let version = diff.version;
        let state = &cells.list.state;
        let overview = ruler.then(|| cells.ruler(cx));
        let list = gpui::list(
            state.clone(),
            cx.processor(move |app, index: usize, _, cx| {
                app.compared_row(version, index, width, cx)
                    .unwrap_or_else(|| div().into_any_element())
            }),
        )
        .size_full();
        let list = div()
            .id(("compared-cells", version))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(list);
        let body = div().flex().flex_1().min_h_0().w_full();
        area.child(match overview {
            Some(ruler) => body.child(list).child(ruler),
            None => body.child(list.vertical_scrollbar(state)),
        })
    }

    fn compared_bar(
        &self,
        diff: &DiffEditor,
        cells: &Cells,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let version = diff.version;
        let half = || row().h_full().flex_1().min_w_0().gap(px(6.));
        let [left, right] = diff.labels();
        let count = match cells.count() {
            (_, 0) if cells.shown.is_none() => String::new(),
            (_, 0) => "No changes".into(),
            (None, 1) => "1 change".into(),
            (None, count) => format!("{count} changes"),
            (Some(at), count) => format!("{} of {count}", at + 1),
        };
        let hides = self.diff_options(&diff.modified).collapses();
        let by_key = |id: &str, item, cx: &App| {
            let id = format!("compared-{version}-{id}");
            self.in_header_as(id, item, cx)
        };
        let tool = |id, code, on, cx: &mut Context<Self>| {
            let tool = button(id, code, (version, None), on, cx);
            by_key(id, tool, cx)
        };
        let unchanged = match cells.unchanged() {
            (false, _) => None,
            (true, true) => Some((ids::SHOW_UNCHANGED, UNFOLD)),
            (true, false) => Some((ids::HIDE_UNCHANGED, FOLD)),
        };
        let name = format!("compared-cells-{version}");
        let tools = self.tool_row(name, "Notebook Diff Editor", cx, |cx| {
            let more = tool_button("compared-more", "More Actions...", cx)
                .child(glyph(MORE, colors.text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    let Some(diff) = app.comparison(version) else {
                        return;
                    };
                    if let Some(cells) = &diff.cells {
                        let menu = app.compared_menu(diff, cells);
                        app.open_menu("compared-more", menu, w, cx);
                    }
                }));
            row()
                .flex_shrink_0()
                .gap(px(6.))
                .child(tool(ids::PREVIOUS, UP, false, cx))
                .child(tool(ids::NEXT, DOWN, false, cx))
                .child(tool(ids::OPEN_FILE, FILE, false, cx))
                .child(tool(ids::COLLAPSE, MAP, hides, cx))
                .children(unchanged.map(|(id, code)| tool(id, code, false, cx)))
                .child(tool(ids::AS_TEXT, TEXT, false, cx))
                .child(by_key("more", more, cx))
        });
        let title = if cells.inline { "Inline" } else { right };
        row()
            .id(("compared-bar", version))
            .h(px(30.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(colors.border))
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .overflow_hidden()
            .when(!cells.inline, |bar| {
                bar.child(half().pl(px(MARGIN)).child(left.to_owned()))
            })
            .child(
                half()
                    .pl(px(MARGIN))
                    .pr(px(6.))
                    .child(title.to_owned())
                    .child(div().flex_1())
                    .child(count)
                    .child(tools),
            )
    }

    /// Lets Tab reach what is in this row.
    fn in_compared(
        &self,
        (version, at): (u64, &Row),
        id: impl std::fmt::Display,
        button: Stateful<Div>,
        cx: &gpui::App,
    ) -> Stateful<Div> {
        self.in_header_as(format!("{}-{id}", at.keys(version)), button, cx)
    }

    fn compared_row(
        &self,
        version: u64,
        index: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let diff = self.comparison(version)?;
        let cells = diff.cells.as_ref()?;
        let shown = cells.shown.as_ref()?;
        let at = cells.list.rows.borrow().get(index)?.clone();
        if self.parts.links.enters(&at.keys(version)) {
            // Tab goes on to rows that weren't in sight.
            let (state, app) = (cells.list.state.clone(), cx.entity());
            cx.defer(move |cx| {
                state.scroll_to_reveal_item(index);
                app.update(cx, |_, cx| cx.notify());
            });
        }
        let colors = theme::palette(cx);
        let frame = Frame {
            version,
            width: (width - 2. * MARGIN - 2.).max(100.),
            colors,
            inline: cells.inline,
            writes: diff.writable(),
        };
        let is_current = cells.current.as_ref() == Some(&at);
        let choice = at.clone();
        let body = div()
            .border_1()
            .rounded(px(4.))
            .border_color(rgb(if is_current {
                colors.accent
            } else {
                colors.border
            }))
            .overflow_hidden();
        let body = match &at {
            Row::Hidden(run) => return Some(self.unchanged(run.clone(), &frame, cx)),
            Row::Metadata => {
                let texts = &shown.metadata;
                let head = Head {
                    row: at.clone(),
                    section: Section::Metadata,
                    title: match texts.changed {
                        true => "Notebook Metadata changed",
                        false => "Notebook Metadata",
                    },
                    note: None,
                    is_open: shown.metadata_open.unwrap_or(texts.changed),
                    changed: texts.changed,
                };
                let open = head.is_open;
                let revert = (texts.changed && frame.writes)
                    .then(|| button(ids::REVERT_ALL, REVERT, (version, Some(at)), false, cx));
                body.child(head.draw(self, &frame, revert, cx))
                    .when(open, |body| {
                        body.child(self.compared_section(diff, "json", texts, &frame, cx))
                    })
            }
            Row::Cell(index) => {
                let is_first = cells.opened.contains(index);
                self.compared_pair(
                    body,
                    diff,
                    &shown.pairs[*index],
                    (*index, is_first),
                    &frame,
                    cx,
                )
            }
        };
        let cell = div()
            .id(("compared-cell", index))
            .px(px(MARGIN))
            .py(px(6.))
            .child(body.on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    if let Some(cells) = app.cells_mut(version)
                        && cells.current.as_ref() != Some(&choice)
                    {
                        cells.current = Some(choice.clone());
                        cx.notify();
                    }
                }),
            ));
        Some(cell.into_any_element())
    }

    /// The row in place of cells that did not change.
    fn unchanged(
        &self,
        run: std::ops::Range<usize>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (version, colors, first) = (frame.version, frame.colors, run.start);
        let show = move |app: &mut Self, cx: &mut Context<Self>| {
            if let Some(cells) = app.cells_mut(version) {
                cells.opened.insert(first);
                cx.notify();
            }
        };
        let unit = if run.len() == 1 { "cell" } else { "cells" };
        div()
            .id(("compared-hidden", first))
            .px(px(MARGIN))
            .py(px(6.))
            .child(
                row()
                    .id("hidden-cells")
                    .named(Role::Group, format!("{} hidden {unit}", run.len()))
                    .h(px(24.))
                    .px(px(4.))
                    .gap(px(6.))
                    .rounded(px(4.))
                    .bg(rgb(colors.chrome))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .on_click(cx.listener(move |app, event: &gpui::ClickEvent, _, cx| {
                        if event.click_count() == 2 {
                            show(app, cx);
                        }
                    }))
                    .child({
                        let at = Row::Hidden(run.clone());
                        let button = named("show-cells", "Show Unchanged Cells", &at, cx)
                            .child(glyph(UNFOLD, colors.dim))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                show(app, cx);
                            }));
                        self.in_compared((version, &at), "show", button, cx)
                    })
                    .child(format!("{} hidden {unit}", run.len())),
            )
            .into_any_element()
    }

    fn compared_pair(
        &self,
        body: Div,
        diff: &DiffEditor,
        pair: &Pair,
        (index, is_first): (usize, bool),
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> Div {
        let version = frame.version;
        let at = Row::Cell(index);
        let place = (version, Some(at.clone()));
        let writes = frame.writes && pair.kind == Kind::Modified;
        let head = |section, title: [&'static str; 2], note| {
            let texts = pair.texts(section);
            let changed = texts.is_some_and(|texts| texts.changed);
            Head {
                row: at.clone(),
                section,
                title: title[usize::from(changed)],
                note,
                is_open: pair.is_open(section),
                changed,
            }
        };
        // What only one side has is on that side.
        let half = |side: Div| match (frame.inline, pair.kind) {
            (false, Kind::Insert) => side.ml(px(frame.width / 2.)),
            (false, Kind::Delete) => side.mr(px(frame.width / 2.)),
            _ => side,
        };

        let mut tools = vec![];
        let input = head(Section::Input, ["Input", "Input changed"], None);
        if pair.place.0.is_some() && diff.modified_path().is_some() {
            tools.push(button(ids::GO_TO_CELL, FILE, place.clone(), false, cx));
        }
        if input.changed && pair.kind == Kind::Modified {
            let path = path_of(&diff.modified);
            let rules = self.rules_of(path.as_deref(), &pair.language);
            let shows = !rules.ignore_trim_whitespace;
            tools.push(button(ids::WHITESPACE, SPACES, place.clone(), shows, cx));
        }
        if input.changed && writes {
            tools.push(button(ids::REVERT_INPUT, REVERT, place.clone(), false, cx));
        }
        if is_first {
            let hide = named("hide-cells", "Hide Unchanged Cells", &at, cx)
                .child(glyph(FOLD, frame.colors.text))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(cells) = app.cells_mut(version) {
                        cells.opened.remove(&index);
                        cx.notify();
                    }
                }));
            tools.push(hide);
        }
        let is_open = input.is_open;
        let mut body = body.child(half(div()).child(input.draw(self, frame, tools, cx)));
        if is_open {
            let texts = &pair.input;
            body = body.child(self.compared_section(diff, &pair.language, texts, frame, cx));
        }

        if !self.hides_compared(diff, ids::HIDE_METADATA) {
            let head = head(Section::Metadata, ["Metadata", "Metadata changed"], None);
            let revert = (head.changed && writes)
                .then(|| button(ids::REVERT_METADATA, REVERT, place.clone(), false, cx));
            let is_open = head.is_open;
            body = body.child(half(div()).child(head.draw(self, frame, revert, cx)));
            if is_open {
                body = body.child(self.compared_section(diff, "json", &pair.metadata, frame, cx));
            }
        }

        if let Some(details) = &pair.details
            && !self.hides_compared(diff, ids::HIDE_OUTPUTS)
        {
            let note =
                (pair.difference == Difference::Metadata).then_some("Output metadata has changed");
            let head = head(Section::Outputs, ["Outputs", "Outputs changed"], note);
            let as_text = pair.outputs_as_text();
            let mut tools = vec![];
            if head.is_open {
                tools.push(button(ids::RENDERING, RENDER, place.clone(), as_text, cx));
            }
            if head.changed && writes {
                tools.push(button(ids::REVERT_OUTPUTS, REVERT, place, false, cx));
            }
            let is_open = head.is_open;
            body = body.child(half(div()).child(head.draw(self, frame, tools, cx)));
            if is_open && as_text {
                body = body.child(self.compared_section(diff, "json", details, frame, cx));
            } else if is_open {
                body = body.child(self.compared_outputs(diff, pair, index, frame, cx));
            }
        }
        body
    }

    fn compared_section(
        &self,
        diff: &DiffEditor,
        language: &str,
        texts: &Texts,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = path_of(&diff.modified);
        let mut options =
            diff::options::Options::new(&self.settings, path.as_deref(), language, false);
        let metrics = self.metrics(path.as_deref(), language);
        let indent = self.settings.indentation(path.as_deref(), language).style;
        options = options.sized(metrics, indent.editor().tab_size);
        let font = (self.settings).editor_font(path.as_deref(), language, cx);
        options.side_by_side = !frame.inline;
        options.automatic = false;
        options.wrap = false;
        div().py(px(6.)).child(texts.diff.cell(
            (options, font),
            frame.width,
            (language, &texts.code),
            cx,
        ))
    }

    fn compared_outputs(
        &self,
        diff: &DiffEditor,
        pair: &Pair,
        index: usize,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = path_of(&diff.modified);
        let view_type = (diff.cells.as_ref()).map_or("", |cells| &cells.view_type);
        let options = Options {
            short_errors: false,
            ..self.settings.notebook(path.as_deref(), view_type)
        };
        let editor = self.metrics(path.as_deref(), "");
        let printed = self.settings.output_font(editor, cx);
        let markup = self.settings.markup_font(editor, cx);
        let sides: &[usize] = match pair.kind {
            Kind::Modified => &[0, 1],
            Kind::Delete => &[0],
            Kind::Insert | Kind::Unchanged => &[1],
        };
        let whole = frame.inline || pair.kind == Kind::Unchanged;
        let width = if whole { frame.width } else { frame.width / 2. };
        let face = outputs::Face {
            options: &options,
            printed: &printed,
            markup: &markup,
            find: None,
            all: None,
            keys: None,
            width: width - 24.,
        };
        let colors = frame.colors;
        let area = div()
            .flex()
            .when(whole, |area| area.flex_col())
            .when(!whole && pair.kind == Kind::Insert, |area| {
                area.justify_end()
            });
        area.children(sides.iter().map(|&side| {
            let has_changed = pair.difference == Difference::Other
                || matches!(pair.kind, Kind::Insert | Kind::Delete);
            let place = (index as u64 * 2 + side as u64, pair.outputs[side].len());
            let parts = pair.outputs[side].iter().enumerate();
            let parts: Vec<_> = parts
                .map(|(at, part)| outputs::still(part, (place.0, at), &face, cx))
                .collect();
            let none = parts.is_empty().then(|| {
                let note = div().text_size(px(12.)).text_color(rgb(colors.dim));
                note.child(say("Cell has no output"))
            });
            div()
                .id(("compared-outputs", side))
                .w(px(width))
                .min_w_0()
                .px(px(12.))
                .py(px(8.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .overflow_hidden()
                .text_color(rgb(colors.text))
                .when(has_changed, |area| area.bg(tint(side, cx)))
                .children(parts)
                .children(none)
        }))
    }
}

impl Head {
    fn draw(
        self,
        app: &Workbench,
        frame: &Frame,
        tools: impl IntoIterator<Item = Stateful<Div>>,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        let (version, colors) = (frame.version, frame.colors);
        let (at, section, is_open) = (self.row, self.section, self.is_open);
        let chevron = match is_open {
            true => icons::CHEVRON_DOWN,
            false => icons::CHEVRON_RIGHT,
        };
        let name = match section {
            Section::Input => "input",
            Section::Metadata => "metadata",
            Section::Outputs => "outputs",
        };
        let head = row();
        #[cfg(feature = "smoke")]
        let head = head.relative().child(probe::mark(name, Some(&at)));
        let spoken = roles::words([self.title, self.note.unwrap_or_default()]);
        let bar = format!("{}-{name}", at.keys(version));
        let tools = app.tool_row(bar, self.title, cx, |cx| {
            let tools = tools.into_iter().map(|mut tool| {
                let id = tool.interactivity().element_id.as_ref();
                let id = id.map(ToString::to_string).unwrap_or_default();
                app.in_compared((version, &at), format!("{name}-{id}"), tool, cx)
            });
            row().children(tools)
        });
        let id = format!("{}-{name}", at.keys(version)).into();
        let head = head
            .id(name)
            .named(Role::Button, spoken)
            .aria_expanded(is_open)
            .h(px(HEADER))
            .px(px(4.))
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(rgb(if self.changed {
                colors.text
            } else {
                colors.dim
            }))
            .hover(move |head| head.hovered(colors))
            .child(
                svg()
                    .data(chevron)
                    .size(px(16.))
                    .flex_shrink_0()
                    .text_color(rgb(colors.dim)),
            )
            .child(
                div()
                    .when(self.changed, |title| {
                        title.font_weight(gpui::FontWeight::BOLD)
                    })
                    .child(self.title),
            )
            .children(
                self.note
                    .map(|note| div().italic().text_color(rgb(colors.dim)).child(note)),
            )
            .child(div().flex_1())
            .child(tools)
            .on_click(cx.listener(move |app, _, _, cx| {
                let Some(cells) = app.cells_mut(version) else {
                    return;
                };
                let Some(shown) = &mut cells.shown else {
                    return;
                };
                match at {
                    Row::Cell(index) => {
                        shown.pairs[index].look.open[section as usize] = Some(!is_open);
                    }
                    _ => shown.metadata_open = Some(!is_open),
                }
                cx.notify();
            }));
        app.whole_line(id, head, cx)
    }
}
