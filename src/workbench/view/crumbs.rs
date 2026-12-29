//! The row above the text of a file, and the list below one of its parts.
use super::title_scroll::Row;
use super::*;
use crate::workbench::crumbs::{List, Pane, Part, Rows};
use crate::workbench::list_commands::List as Lists;

const ROW: f32 = 22.;
/// The field of a search above the rows.
const FIELD: f32 = 37.;

/// `text` is for the part below the pointer, `bright` for the one with the
/// keyboard.
fn crumb_colors(cx: &gpui::App) -> theme::Palette {
    let mut p = theme::palette(cx);
    let named =
        |part: &str, usual| theme::color(cx, &format!("breadcrumb.{part}"), p.editor, usual);
    let dim = named("foreground", p.dim);
    let text = named("focusForeground", p.text);
    let bright = named("activeSelectionForeground", p.text);
    (p.dim, p.text, p.bright) = (dim, text, bright);
    p
}

impl Workbench {
    /// `more` comes between the icon and the name of the file.
    pub(super) fn crumbs_view(
        &self,
        group: usize,
        title: &str,
        more: Vec<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let colors = crumb_colors(cx);
        let line = row()
            .id(("crumbs", group))
            .h(px(23.))
            .flex_shrink_0()
            .pl(px(14.))
            .gap(px(4.))
            .text_size(px(12.))
            .bg(theme::line(cx, "breadcrumb.background"))
            .border_b_1()
            .border_color(theme::line(cx, "editorGroupHeader.border"))
            .text_color(rgb(colors.dim));
        let Some(pane) = self.crumbs.pane(group) else {
            // A new file has no place yet, only a name.
            return (self.settings.get("breadcrumbs.enabled", "") != false).then(|| {
                line.pr(px(14.))
                    .overflow_hidden()
                    .children(more)
                    .child(title.to_owned())
            });
        };
        if !pane.shown() {
            return (!more.is_empty()).then(|| line.pr(px(14.)).overflow_hidden().children(more));
        }
        let mut more = Some(more);
        // Room on the inside would count as something to scroll to.
        let mut line = line
            .pl(px(0.))
            .overflow_x_scroll()
            .track_scroll(&pane.scroll);
        for (ix, part) in pane.parts.iter().enumerate() {
            if ix > 0 {
                let glyph = self
                    .product_icons
                    .get("chevron-right", icons::CHEVRON_RIGHT);
                line = line.child(icon(glyph, 14., colors.dim).flex_shrink_0());
            }
            let more = match part {
                Part::File(_) => more.take().unwrap_or_default(),
                _ => vec![],
            };
            let crumb = self.crumb(group, pane, (ix, part), title, more, cx);
            line = line.child(crumb.when(ix == 0, |s| s.ml(px(14.))));
        }
        let current = self.crumb_current(pane, title);
        let line = line
            .children(more.unwrap_or_default())
            .when(pane.parts.is_empty(), |s| {
                s.child(div().ml(px(14.)).child(say("no elements")))
            })
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(10.))
                    .id("crumbs-focus")
                    .named(Role::Group, "Breadcrumbs")
                    .when(self.groups.focused() == group, |s| {
                        s.reads(current).track_focus(&self.crumbs.focus)
                    }),
            )
            .children(self.title_bars().bar(Row::Crumbs, group, &pane.scroll, cx));
        let Some(kind) = self.editor_kind(group, cx) else {
            return Some(line);
        };
        Some(
            row()
                .id(("crumbs-and-kind", group))
                .flex_shrink_0()
                .child(line.flex_1().min_w_0())
                .child(kind),
        )
    }

    /// The name of the editor that shows a file, when there are others.
    pub(super) fn editor_kind(
        &self,
        group: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let ix = self.groups.selected(group)?;
        let choice = self.editor_choice(ix)?;
        let colors = theme::palette(cx);
        let label = choice.label().to_owned();
        let hint = format!("Editor: {label}");
        let glyph = (self.product_icons).get("chevron-down", icons::CHEVRON_DOWN);
        Some(
            row()
                .id(("editor-kind", group))
                .named(Role::Button, hint.clone())
                .flex_shrink_0()
                .h(px(23.))
                .pl(px(8.))
                .pr(px(14.))
                .gap(px(3.))
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .cursor_pointer()
                .hover(move |s| s.text_color(rgb(colors.text)))
                .child(label)
                .child(icon(glyph, 14., colors.dim))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .on_click(cx.listener(move |app, _, w, cx| {
                    if app.groups.selected(group) == Some(ix) {
                        app.show_editor_choice(ix, w, cx);
                    }
                })),
        )
    }

    /// Pages for a file without a text have this row only for the choice.
    pub(super) fn page_kind(
        &self,
        group: usize,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let colors = theme::palette(cx);
        let kind = self.editor_kind(group, cx)?;
        let title = div().flex_1().min_w_0().truncate().pl(px(14.));
        Some(
            row()
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .child(title.child(name(path)))
                .child(kind),
        )
    }

    /// What the keys of the breadcrumbs are at: a row of the open list, or
    /// else one of the parts.
    fn crumb_current(&self, pane: &Pane, title: &str) -> Option<roles::Current> {
        let row = |list: &List| {
            let index = list.selected?;
            let (name, depth, open) = match &list.rows {
                Rows::Files { rows, .. } => {
                    let row = rows.get(index)?;
                    (name(&row.path), row.depth, row.open)
                }
                Rows::Symbols { rows, .. } => {
                    let row = rows.get(index)?;
                    let symbol = &pane.tree.item(row.item).symbol;
                    let name = roles::words([&*symbol.name, symbol.kind_label()]);
                    (name, row.depth, row.open)
                }
            };
            Some(roles::Current {
                role: gpui::Role::TreeItem,
                name,
                index,
                depth,
                open,
            })
        };
        let part = || {
            let index = self.crumbs.at?;
            let name = match pane.parts.get(index)? {
                Part::Folder { name, .. } => name.clone(),
                Part::File(_) => title.to_owned(),
                Part::Symbol(item) => pane.tree.item(*item).symbol.name.clone(),
                Part::Symbols => "Symbols".to_owned(),
            };
            Some(roles::Current {
                role: gpui::Role::TreeItem,
                name,
                index,
                depth: 0,
                open: None,
            })
        };
        let list = self.crumbs.list.as_ref();
        list.and_then(row).or_else(part)
    }

    fn crumb(
        &self,
        group: usize,
        pane: &Pane,
        (ix, part): (usize, &Part),
        title: &str,
        more: Vec<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = crumb_colors(cx);
        let here = self.groups.focused() == group;
        let active = here && self.crumbs.at == Some(ix);
        let list = (self.crumbs.list.as_ref()).filter(|list| here && list.part == ix);
        let icons = pane.options().is_some_and(|options| options.icons);
        let (image, text) = match part {
            Part::Folder { name, .. } => (None, name.clone()),
            Part::File(path) => {
                let image = icons.then(|| self.file_icons.file(path, &pane.language, cx));
                (image, title.to_owned())
            }
            Part::Symbol(item) => {
                let symbol = &pane.tree.item(*item).symbol;
                let glyph = symbol.glyph().unwrap_or(icons::INFO);
                let image = (icons && !symbol.is_provider())
                    .then(|| icon(glyph, 14., symbol.color(colors.dim, cx)).into_any_element());
                (image, symbol.name.clone())
            }
            Part::Symbols => (None, "…".into()),
        };
        row()
            .id(("crumb", ix))
            .named(Role::Button, text.clone())
            .relative()
            .flex_shrink_0()
            .whitespace_nowrap()
            .gap(px(4.))
            .rounded(px(3.))
            .cursor_pointer()
            .hover(move |s| s.text_color(rgb(colors.text)))
            .when(active, |s| s.text_color(rgb(colors.bright)))
            .children(image)
            .children(more)
            .child(text)
            // The part that is open must not lose the keyboard before the
            // click on it.
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_click(cx.listener(move |app, _, w, cx| app.click_crumb(group, ix, w, cx)))
            .map(|s| self.drag_crumb(s, pane, part, cx))
            .when_some(list, |s, list| s.child(self.crumb_list(list, cx)))
    }

    fn crumb_list(&self, list: &List, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let rows = uniform_list(
            "crumb-rows",
            list.len(),
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|row| app.crumb_row(row, cx)).collect()
            }),
        )
        .size_full()
        .track_scroll(&list.scroll);
        let rows = self.dress(Lists::Crumbs, rows, cx);
        let room = self.crumbs.room;
        let wide = f32::from(room.width) - 8.;
        let width = (wide / 4.17).max(240.).min(wide);
        let most = (f32::from(room.height) * 0.7).min(300.) - 16.;
        let field = self.search_field(Lists::Crumbs, cx);
        // The list keeps room for some rows while a search hides them.
        let count = list.len().max(if field.is_some() { 3 } else { 0 });
        let more = if field.is_some() { FIELD } else { 0. };
        let height = (count as f32 * ROW + 4. + more).min(most);
        div().absolute().left_0().top(relative(1.)).child(
            gpui::deferred(
                gpui::anchored().snap_to_window_with_margin(px(4.)).child(
                    div()
                        .id("crumb-list")
                        .rows("Breadcrumbs", list.len())
                        .occlude()
                        .children(webview_cutout(cx))
                        .mt(px(2.))
                        .w(px(width))
                        .h(px(height))
                        .py(px(1.))
                        .bg(rgb(theme::color(
                            cx,
                            "breadcrumbPicker.background",
                            colors.editor,
                            colors.picker,
                        )))
                        .border_1()
                        .border_color(theme::line(cx, "widget.border"))
                        .rounded(px(3.))
                        .raised(colors)
                        .text_size(px(13.))
                        .text_color(rgb(colors.sidebar_text))
                        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                        .flex()
                        .flex_col()
                        .children(field)
                        .child(div().flex_1().min_h_0().child(rows)),
                ),
            )
            .with_priority(2),
        )
    }

    pub(super) fn crumb_row(&self, index: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx).with_keyboard();
        let list = self.crumbs.list.as_ref()?;
        let line = |depth: usize, open: Option<bool>, cx: &mut Context<Self>| {
            let chevron = open.map(|open| {
                let glyph = match open {
                    true => self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                    false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
                };
                div()
                    .id("chevron")
                    .child(icon(glyph, 16., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        if app.is_pinned(Lists::Crumbs, index) {
                            return app.fold_pinned(Lists::Crumbs, index, w, cx);
                        }
                        app.turn_crumb_row(index);
                        cx.notify();
                    }))
            });
            list_row(index, list.selected == Some(index), colors)
                .branch(depth, open)
                .pl(px(8. + self.indent_of(depth)))
                .map(|s| match chevron {
                    Some(chevron) => s.child(chevron),
                    None => s.child(div().w(px(16.)).flex_shrink_0()),
                })
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    app.click_crumb_row(index, event, w, cx)
                }))
        };
        let text = |text: String| div().min_w_0().truncate().child(text);
        let found = |text: &str, cx: &gpui::App| {
            (div().min_w_0().truncate()).child(self.found_text(Lists::Crumbs, text, cx))
        };
        Some(match &list.rows {
            Rows::Files { rows, folder, .. } => {
                let row = rows.get(index)?;
                let root = folder.is_none() && row.depth == 0;
                let image = match row.open {
                    Some(open) => (self.file_icons.folder(&row.path, root, open, cx))
                        .map(IntoElement::into_any_element),
                    None => {
                        let language = document::language(&row.path);
                        Some(self.file_icons.file(&row.path, language, cx))
                    }
                };
                let title = match root {
                    true => (self.workspace.project.relative(&row.path))
                        .to_string_lossy()
                        .into_owned(),
                    false => name(&row.path),
                };
                let held = list.selected == Some(index);
                line(row.depth, row.open, cx)
                    .says(title.clone())
                    .children(image)
                    .child(found(&title, cx).flex_1())
                    .map(|s| self.mark_file(s, &row.path, (In::Explorer, held), cx))
                    .map(|s| self.tip(s, (Lists::Crumbs, index), self.path_tip(&row.path), cx))
            }
            Rows::Symbols { rows, .. } => {
                let row = rows.get(index)?;
                let pane = self.crumbs.pane(self.groups.focused())?;
                let symbol = &pane.tree.item(row.item).symbol;
                let icons = self.settings.get("outline.icons", "") != false;
                let glyph = symbol.glyph().unwrap_or(icons::INFO);
                let detail = symbol.detail.as_deref().unwrap_or_default();
                line(row.depth, row.open, cx)
                    .says(roles::words([&*symbol.name, symbol.kind_label(), detail]))
                    .when(icons && !symbol.is_provider(), |s| {
                        s.child(icon(glyph, 16., symbol.color(colors.sidebar_text, cx)))
                    })
                    .child(found(&symbol.name, cx).when(symbol.deprecated, |s| s.line_through()))
                    .child(
                        text(symbol.detail.clone().unwrap_or_default())
                            .flex_1()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim)),
                    )
            }
        })
    }
}
