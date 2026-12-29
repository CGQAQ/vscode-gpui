use super::*;
use crate::host::refactor::Kind;
use crate::workbench::{list_commands::List, locale::phrase};
use gpui::{App, HighlightStyle, StyledText, rgba};
use refactor::{Live, Model, Row, Snippet};

/// The old and the new text of a change next to each other.
fn changed(snippet: &Snippet, cx: &App) -> StyledText {
    let Snippet {
        prefix,
        removed,
        inserted,
        suffix,
    } = snippet;
    let (red, green) = (0xf8514938, 0x2ea04338);
    let background = |key, usual| Some(rgba(theme::ink(cx, key, usual, usual)).into());
    let old = HighlightStyle {
        background_color: background("diffEditor.removedTextBackground", red),
        strikethrough: Some(gpui::StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
        ..Default::default()
    };
    let new = HighlightStyle {
        background_color: background("diffEditor.insertedTextBackground", green),
        ..Default::default()
    };
    let middle = prefix.len() + removed.len();
    let parts = [
        (prefix.len()..middle, old),
        (middle..middle + inserted.len(), new),
    ];
    let parts = parts.into_iter().filter(|(range, _)| !range.is_empty());
    StyledText::new(format!("{prefix}{removed}{inserted}{suffix}"))
        .with_highlights(parts.collect::<Vec<_>>())
}

/// What a change does, in the words of VS Code.
fn snippet_words(snippet: &Snippet, line: usize) -> String {
    let line = line + 1;
    let (old, new) = (snippet.removed.trim(), snippet.inserted.trim());
    let text = match (old.is_empty(), new.is_empty()) {
        (false, false) => format!("line {line}, replacing {old} with {new}"),
        (false, true) => format!("line {line}, removing {old}"),
        _ => format!("line {line}, inserting {new}"),
    };
    phrase(&text).into_owned()
}

/// What happens to a file. `edits` tells whether its text changes too.
fn file_words(kind: Option<Kind>, name: &str, target: Option<&str>, edits: bool) -> String {
    let text = match (kind, target) {
        (Some(Kind::Rename), Some(target)) => format!("Renaming {name} to {target}"),
        (Some(Kind::Create), _) => format!("Creating {name}"),
        (Some(Kind::Delete), _) => format!("Deleting {name}"),
        _ => return phrase(&format!("{name}, making text edits")).into_owned(),
    };
    let text = match edits {
        true => format!("{text}, also making text edits"),
        false => text,
    };
    phrase(&text).into_owned()
}

/// A button beside the one that most people want.
fn secondary_button(id: &'static str, text: &'static str, cx: &App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let color = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
    let usual = |key, color: u32| rgba(theme::ink(cx, key, color << 8 | 0xff, color << 8 | 0xff));
    let hover = color("button.secondaryHoverBackground", 0x323637ff, 0xffffffff);
    row()
        .id(id)
        .named(Role::Button, text)
        .h(px(26.))
        .px(px(10.))
        .text_size(px(12.))
        .justify_center()
        .bg(usual("button.secondaryBackground", colors.hover))
        .text_color(usual("button.secondaryForeground", colors.text))
        .border_1()
        .border_color(color("button.secondaryBorder", 0xcccccc26, 0x61616126))
        .rounded(px(2.))
        .hover(move |s| s.bg(hover))
        .cursor_pointer()
        .child(say(text))
}

impl Workbench {
    pub(super) fn refactor_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let view = &self.refactor;
        let panel = col().size_full();
        let Some(live) = &view.live else {
            let text = "Invoke a code action, like rename, to see a preview of its changes here.";
            let panel = (panel.id("refactor-preview")).named(Role::Group, "Refactor Preview");
            return panel.track_focus(&view.focus).child(
                div()
                    .px(px(20.))
                    .py(px(10.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.text))
                    .child(gpui::text!(text)),
            );
        };
        let generation = live.generation;
        let list = uniform_list(
            "refactor-changes",
            live.rows.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let live = app.refactor.live.as_ref();
                let Some(live) = live.filter(|live| live.generation == generation) else {
                    return Vec::new();
                };
                range.map(|row| app.refactor_row(live, row, cx)).collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .track_scroll(&view.scroll)
        .text_color(rgb(colors.text));
        let list = self.dress(List::Refactor, list, cx);
        let ready = live.model.any_checked();
        let buttons = row()
            .flex_shrink_0()
            .px(px(20.))
            .py(px(8.))
            .gap(px(8.))
            .child({
                let button = button_base("refactor-apply", "Apply", cx);
                if ready {
                    let button =
                        button.on_click(cx.listener(|app, _, w, cx| {
                            app.refactor_command(refactor::APPLY, w, cx)
                        }));
                    self.reachable(refactor::APPLY, button, cx)
                } else {
                    button.opacity(0.5)
                }
            })
            .child({
                let button = secondary_button("refactor-discard", "Discard", cx);
                let button = button.on_click(
                    cx.listener(|app, _, w, cx| app.refactor_command(refactor::DISCARD, w, cx)),
                );
                self.reachable(refactor::DISCARD, button, cx)
            });
        let field = self.search_field(List::Refactor, cx);
        let list = col().flex_1().min_h_0().children(field).child(list);
        let body = panel.child(list).child(buttons);
        #[cfg(feature = "smoke")]
        let body = body.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.refactor.bounds = bounds;
        }));
        body.id("refactor-preview")
            .rows("Refactor Preview", live.rows.len())
            .track_focus(&view.focus)
    }

    /// The button that changes the groups, if there is more than one type.
    pub(super) fn refactor_tools(&self, tools: Div, bar: &Bar, cx: &mut Context<Self>) -> Div {
        let live = self.refactor.live.as_ref();
        let Some(live) = live.filter(|live| live.model.grouped()) else {
            return tools;
        };
        let (id, title, name, glyph) = match live.grouped_by_type() {
            true => (
                refactor::BY_FILE,
                "Group Changes By File",
                "ungroup-by-ref-type",
                '\u{eb98}',
            ),
            false => (
                refactor::BY_TYPE,
                "Group Changes By Type",
                "group-by-ref-type",
                '\u{eb97}',
            ),
        };
        let glyph = self.product_icons.get(name, icons::drawn(glyph));
        tools.children(self.head_tool(bar, id, glyph, title, cx))
    }

    pub(super) fn refactor_row(
        &self,
        live: &Live,
        i: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let generation = live.generation;
        let row = live.rows[i];
        let line = list_row(i, live.at() == Some(i), colors)
            .branch(live.depth(row), live.is_open(row))
            .follows(live.at() == Some(i), self)
            .aria_toggled(live.model.is_checked(row).into())
            .pl(px(8. + self.indent_of(live.depth(row))))
            .child(match live.is_open(row) {
                Some(open) => {
                    let glyph = match open {
                        true => (self.product_icons).get("chevron-down", icons::CHEVRON_DOWN),
                        false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
                    };
                    div()
                        .id(("refactor-fold", i))
                        .flex_shrink_0()
                        .child(icon(glyph, 16., colors.text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            if app.is_pinned(List::Refactor, i) {
                                return app.fold_pinned(List::Refactor, i, w, cx);
                            }
                            app.turn_in_refactoring(generation, i, cx);
                        }))
                        .into_any_element()
                }
                None => div().size(px(16.)).flex_shrink_0().into_any_element(),
            });
        let (line, tooltip) = match row {
            Row::Category(ix) => self.refactor_type(line, live, ix, cx),
            Row::File(category, file) => {
                let line = line.child(self.refactor_check(live, i, cx));
                self.refactor_file(line, live, category, file, cx)
            }
            Row::Text(_, file, ix) => {
                let edit = &live.model.edits[ix];
                let label = edit.label.as_deref().unwrap_or_default();
                let tooltip = match edit.description.as_deref() {
                    Some(text) if !text.is_empty() => format!("{label} - {text}"),
                    _ => label.to_owned(),
                };
                let snippet = live.model.snippet(file, ix);
                let line = line
                    .says(roles::words([
                        &*snippet_words(&snippet, edit.start.line),
                        &tooltip,
                    ]))
                    .child(self.refactor_check(live, i, cx))
                    .children(self.refactor_icon(live, ix, colors))
                    .child(div().min_w_0().truncate().child(changed(&snippet, cx)));
                (line, tooltip)
            }
        };
        line.when(live.model.is_disabled(row), |s| s.opacity(0.5))
            .when(!tooltip.is_empty(), |s| {
                self.tip(s, (List::Refactor, i), tooltip, cx)
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.refactor_menu(generation, i, event.position, w, cx);
                }),
            )
            .on_click(cx.listener(move |app, event, w, cx| {
                app.refactor_clicked(generation, i, event, w, cx)
            }))
    }

    fn refactor_check(&self, live: &Live, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let row = live.rows[i];
        let generation = live.generation;
        let checked = live.model.is_checked(row);
        let count = usize::from(checked);
        replace_review::check(count, 1, theme::palette(cx))
            .id(("refactor-check", i))
            .named(Role::CheckBox, "Include")
            .aria_toggled(match checked {
                true => gpui::accesskit::Toggled::True,
                false => gpui::accesskit::Toggled::False,
            })
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                let live = app.refactor.live.as_ref();
                if live.is_some_and(|live| live.generation == generation) {
                    app.check_refactoring(row, cx);
                }
            }))
    }

    fn refactor_icon(&self, live: &Live, ix: usize, colors: theme::Palette) -> Option<gpui::Svg> {
        let edit = &live.model.edits[ix];
        let glyph = icons::codicon(edit.icon?)?;
        let glyph = (self.product_icons).get(edit.icon_id.as_deref()?, &glyph);
        Some(icon(glyph, 16., colors.text))
    }

    fn refactor_type(
        &self,
        line: Stateful<Div>,
        live: &Live,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, String) {
        let colors = theme::palette(cx);
        let category = &live.model.categories[ix];
        let edit = &live.model.edits[category.sample];
        let description = edit.description.clone().unwrap_or_default();
        let glyph = self.refactor_icon(live, category.sample, colors);
        let plain = category.label.is_empty().then(|| {
            let glyph = icons::drawn('\u{eb60}');
            icon(
                self.product_icons.get("symbol-file", glyph),
                16.,
                colors.text,
            )
        });
        let title = Model::title(&category.label);
        let line = line
            .says(roles::words([title, &description]))
            .children(glyph.or(plain))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(self.found_text(List::Refactor, title, cx)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(description.clone()),
            );
        (line, description)
    }

    fn refactor_file(
        &self,
        line: Stateful<Div>,
        live: &Live,
        category: Option<usize>,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, String) {
        let colors = theme::palette(cx);
        let file = &live.model.files[ix];
        let shown = |place: &host::refactor::Place| match &place.path {
            Some(path) => self.workspace.project.label(path),
            None => place.uri.clone(),
        };
        let operation = live.model.operation(category, ix);
        let (details, struck) = match operation {
            Some(Kind::Rename) => ("(renaming)", false),
            Some(Kind::Create) => ("(creating)", false),
            Some(Kind::Delete) => ("(deleting)", true),
            _ => ("", false),
        };
        let target = file
            .target
            .as_ref()
            .filter(|_| operation == Some(Kind::Rename));
        let (title, folder) = match target {
            Some(target) => (format!("{} → {}", shown(&file.place), shown(target)), None),
            None => {
                let folder = match &file.place.path {
                    Some(path) => path.parent().map(|dir| self.workspace.project.label(dir)),
                    None => Path::new(&file.place.uri)
                        .parent()
                        .map(crate::remote::label),
                };
                (file.name(), folder)
            }
        };
        // A search looks at the name of the file alone.
        let marked = match target {
            Some(_) => StyledText::new(title.clone()),
            None => self.found_text(List::Refactor, &title, cx),
        };
        let path = file.place.path.clone().unwrap_or_default();
        let edits = !live.model.texts_of(category, ix).is_empty();
        let target = target.map(shown);
        let words = file_words(operation, &shown(&file.place), target.as_deref(), edits);
        let line = self.mark_file(line, &path, (In::Preview, false), cx);
        let line = line
            .says(words)
            .child(self.file_icons.file(&path, document::language(&path), cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(struck, |s| s.line_through())
                    .child(marked),
            )
            .children(folder.filter(|text| !text.is_empty()).map(|text| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(text)
            }))
            .when(!details.is_empty(), |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(details),
                )
            });
        (line, shown(&file.place))
    }
}
