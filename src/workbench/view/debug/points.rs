//! The breakpoints in Run and Debug.
use super::*;
use crate::workbench::debug::{glyph, list, list::Row, memory_range, tree};
use crate::workbench::list_commands::List;
use gpui::ClickEvent;
use view_locations::Builtin;

static PRESENTATION: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eb86}').unwrap());
static MEMORY: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ebb8}').unwrap());
static ACTIVATE: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea97}').unwrap());

/// The number of the line, after the name of the mode if there is one.
fn badge(mode: Option<&str>, place: String) -> String {
    match mode {
        Some(mode) => format!("{mode}: {place}"),
        None => place,
    }
}

/// The entries for one breakpoint, and then the ones for all of them.
fn row_menu(row: &Row, has_modes: bool, has_address: bool) -> NativeMenu {
    let edits: &[(&str, &'static str)] = match row {
        Row::Data(_) if has_address => &[
            ("Edit Address…", memory_range::EDIT),
            ("Edit Condition…", "debug.editBreakpoint"),
            ("Edit Hit Count…", "debug.editFunctionBreakpointHitCount"),
        ],
        Row::Function(_) => &[
            ("Edit Function Condition…", "debug.editFunctionBreakpoint"),
            ("Edit Hit Count…", "debug.editFunctionBreakpointHitCount"),
        ],
        Row::Data(_) => &[
            ("Edit Condition…", "debug.editBreakpoint"),
            ("Edit Hit Count…", "debug.editFunctionBreakpointHitCount"),
        ],
        Row::Source(_) | Row::Exception(_) => &[("Edit Condition…", "debug.editBreakpoint")],
        Row::Generated(_) | Row::Instruction(_) | Row::File(_) => &[],
    };
    let mut menu = NativeMenu::new();
    let removes;
    let modes: &[(&str, &'static str)] = &[("Edit Mode…", list::MODE)];
    let mut groups = vec![edits];
    if has_modes {
        groups.push(modes);
    }
    if !matches!(row, Row::Exception(_)) {
        let remove = match row {
            Row::File(_) => "Remove Breakpoints in File",
            _ => "Remove Breakpoint",
        };
        removes = [
            (remove, "debug.removeBreakpoint"),
            (
                "Remove All Breakpoints",
                "workbench.debug.viewlet.action.removeAllBreakpoints",
            ),
        ];
        groups.push(&removes);
        groups.push(&[
            (
                "Enable All Breakpoints",
                "workbench.debug.viewlet.action.enableAllBreakpoints",
            ),
            (
                "Disable All Breakpoints",
                "workbench.debug.viewlet.action.disableAllBreakpoints",
            ),
            (
                "Reapply All Breakpoints",
                "workbench.debug.viewlet.action.reapplyBreakpointsAction",
            ),
        ]);
    }
    for group in groups.into_iter().filter(|group| !group.is_empty()) {
        if !menu.is_empty() {
            menu = menu.separator();
        }
        for (title, id) in group {
            menu = menu.menu(*title, Box::new(Cmd(id)));
        }
    }
    menu
}

impl Workbench {
    /// The bar that Run and Debug is in.
    pub(super) fn debug_side(&self) -> Side {
        self.view_locations.builtin_side(Builtin::Debug)
    }

    pub(super) fn point_tools(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let colors = theme::palette(cx);
        let is_off = self.debug.is_inactive;
        let bar = self.toolbar(toolbars::VIEW, cx);
        let point = self.header_button(
            &bar,
            "debug.functionAdd",
            "Add Function Breakpoint",
            icons::ADD,
            cx,
        );
        let bytes = self.debug.supports_bytes.then(|| {
            self.header_button(
                &bar,
                memory_range::ADD,
                "Add Data Breakpoint at Address",
                (self.product_icons).get("watch-expressions-add-data-breakpoint", &MEMORY),
                cx,
            )
        });
        let rest = [
            self.header_button(
                &bar,
                "workbench.debug.viewlet.action.toggleBreakpointsActivatedAction",
                "Toggle Activate Breakpoints",
                &ACTIVATE,
                cx,
            )
            .map(|button| button.when(is_off, |s| s.chosen(colors))),
            self.header_button(
                &bar,
                "workbench.debug.viewlet.action.toggleBreakpointsPresentation",
                "Toggle Breakpoints View Presentation",
                self.product_icons.get("list-tree", &PRESENTATION),
                cx,
            )
            .map(|button| button.when(self.debug.is_tree, |s| s.chosen(colors))),
            self.header_button(
                &bar,
                "workbench.debug.viewlet.action.removeAllBreakpoints",
                "Remove All Breakpoints",
                icons::close_all(),
                cx,
            ),
        ];
        let hidden = self.hidden_button(&bar, "points-hidden", cx);
        let first = [point, bytes.flatten()].into_iter();
        (first.chain(rest).chain([hidden])).flatten().collect()
    }

    pub(in crate::workbench::view) fn point_list(&self, cx: &mut Context<Self>) -> Div {
        let shown = (self.debug.list.wanted.as_ref()).map(|_| self.debug.shown_points());
        let hides = |row: &Row| shown.as_ref().is_some_and(|rows| !rows.contains(row));
        let mut list = col()
            .id("breakpoint-list")
            .rows("Breakpoints", self.debug.rows().len())
            .w_full()
            .flex_shrink_0()
            .key_context("Breakpoints")
            .on_key_down(cx.listener(|app, event, w, cx| app.point_list_key(event, w, cx)))
            .when_some(self.debug.list.focus.as_ref(), |s, focus| {
                s.track_focus(focus)
            });
        let chosen = &self.debug.list;
        let buttons = |row: &Row| {
            let at = chosen.chosen.as_ref() == Some(row);
            self.row_buttons("breakpoint", chosen.focus.as_ref().filter(|_| at), row)
        };
        let mut index = 0;
        let mut add = |list: Stateful<Div>, row, name: String, inner, cx: &mut Context<Self>| {
            index += 1;
            let is_chosen = self.debug.list.chosen.as_ref() == Some(&row);
            let open = match &row {
                Row::File(path) => Some(self.debug.is_open(path)),
                _ => None,
            };
            let depth = usize::from(self.debug.is_tree && matches!(row, Row::Source(_)));
            let line = self.point_row(index, row, inner, cx);
            let line = line.role(Role::TreeItem).says(name).branch(depth, open);
            list.child(line.aria_selected(is_chosen).follows(is_chosen, self))
        };
        for (i, point) in self.debug.exceptions.iter().enumerate() {
            let row = Row::Exception(point.filter.clone());
            if hides(&row) {
                continue;
            }
            let mode = self.debug.mode_label(point.mode.as_deref());
            let name = spoken_point(&point.label, mode.unwrap_or_default(), point.enabled);
            let bar = buttons(&row);
            let inner = self.exception_row(i, point, mode, cx);
            list = add(list, row, name, bar.close(inner, cx), cx);
        }
        for (i, point) in self.debug.functions.iter().enumerate() {
            let row = Row::Function(point.id.clone());
            if hides(&row) {
                continue;
            }
            let bar = buttons(&row);
            let inner = self.function_row(i, point, self.debug.is_inactive, cx);
            let name = spoken_point(&point.function_name, "", point.enabled);
            list = add(list, row, name, bar.close(inner, cx), cx);
        }
        for (i, point) in self.debug.data.iter().enumerate() {
            let row = Row::Data(point.id.clone());
            if hides(&row) {
                continue;
            }
            let bar = buttons(&row);
            let inner = self.data_row(i, point, self.debug.is_inactive, cx);
            let name = spoken_point(&point.label, "", point.enabled);
            list = add(list, row, name, bar.close(inner, cx), cx);
        }
        for point in &self.debug.generated {
            let row = Row::Generated(point.id.clone());
            if hides(&row) {
                continue;
            }
            let binding = &point.binding;
            let words = binding.words();
            let mut summary = words.summary();
            if point.requested != binding.line {
                if !summary.is_empty() {
                    summary.push_str(" | ");
                }
                summary.push_str(&format!("Requested line {}", point.requested));
            }
            let source = format!("Debug source · {}:{}", point.title, binding.line);
            let tip = words.tip(self.debug.is_inactive, &source);
            let place = format!("{}, line {}", point.title, binding.line);
            let name = spoken_point(&place, &summary, binding.enabled);
            let tone = binding.tone(self.debug.is_inactive);
            let bar = buttons(&row);
            let inner = self.source_row(
                &row,
                (binding.glyph(), tone, binding.enabled),
                (point.title.clone(), String::new()),
                badge(
                    self.debug.mode_label(binding.mode.as_deref()),
                    binding.line.to_string(),
                ),
                [summary, tip],
                cx,
            );
            list = add(list, row, name, bar.close(inner, cx), cx);
        }
        for row in self.debug.file_rows() {
            if hides(&row) {
                continue;
            }
            let point = match &row {
                Row::File(path) => {
                    let bar = buttons(&row);
                    let inner = self.file_row(path, cx);
                    let name = self.point_file_words(path);
                    list = add(list, row, name, bar.close(inner, cx), cx);
                    continue;
                }
                Row::Source(id) => self.debug.point(id),
                _ => None,
            };
            let Some(point) = point else {
                continue;
            };
            let (marker, tone) = point.mark(self.debug.is_inactive);
            let relative = |path: &Path| self.workspace.project.relative(path);
            // The row above has the name of the file.
            let (title, folder) = match self.debug.is_tree {
                true => (self.point_text(point, cx), String::new()),
                false => {
                    let folder = relative(&point.path);
                    let folder = folder.parent().unwrap_or(Path::new(""));
                    (name(&point.path), folder.display().to_string())
                }
            };
            let words = self.point_words(point);
            let summary = words.summary();
            let tip = words.tip(self.debug.is_inactive, &point.path.display().to_string());
            let mode = self.debug.mode_label(point.mode.as_deref());
            let place = place_words(point.line, point.column);
            let spoken = match self.debug.is_tree {
                // The row above has the name of the file.
                true => roles::words([&*place, &title]),
                false => roles::words([&*title, &*folder, &place]),
            };
            let more = roles::words([mode.unwrap_or_default(), &summary]);
            let spoken = spoken_point(&spoken, &more, point.enabled);
            let is_tree = self.debug.is_tree;
            let place = match point.column {
                Some(column) => format!("{}:{column}", point.line),
                None => point.line.to_string(),
            };
            let place = badge(mode, place);
            let bar = buttons(&row);
            let inner = self.source_row(
                &row,
                (glyph(marker), tone, point.enabled),
                (title, folder),
                place,
                [summary, tip],
                cx,
            );
            let inner = inner.when(is_tree, |s| s.pl(px(20. + self.indent_of(1))));
            list = add(list, row, spoken, bar.close(inner, cx), cx);
        }
        for point in &self.debug.instructions {
            let row = Row::Instruction(point.id.clone());
            if hides(&row) {
                continue;
            }
            let bar = buttons(&row);
            let inner = self.instruction_point(point, cx);
            let place = format!("Instruction at {}", point.address);
            let more = point.message.as_deref().unwrap_or_default();
            let name = spoken_point(&place, more, point.enabled);
            list = add(list, row, name, bar.close(inner, cx), cx);
        }
        self.with_field(List::Points, list, cx)
    }

    /// "a.rs, 2 breakpoints, disabled, src"
    fn point_file_words(&self, path: &Path) -> String {
        let points = self.debug.points_in(path);
        let state = match tree::state(&points) {
            Some(true) => "",
            Some(false) => "disabled",
            None => "some disabled",
        };
        let count = roles::counted(points.len(), "breakpoint");
        let folder = path.parent().map(|dir| self.workspace.project.label(dir));
        roles::words([&*name(path), &*count, state, &*folder.unwrap_or_default()])
    }

    /// The row above the breakpoints of a file.
    fn file_row(&self, path: &Path, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let is_open = self.debug.is_open(path);
        let is_chosen = (self.debug.list.chosen.as_ref())
            .is_some_and(|row| matches!(row, Row::File(other) if other == path));
        let state = tree::state(&self.debug.points_in(path));
        let relative = self.workspace.project.label(path);
        let folder = path.parent().map(|dir| self.workspace.project.label(dir));
        let folder = folder.unwrap_or_default();
        let (switched, removed) = (Row::File(path.to_owned()), Row::File(path.to_owned()));
        let glyph = match is_open {
            true => icons::CHEVRON_DOWN,
            false => icons::CHEVRON_RIGHT,
        };
        let mark = match state {
            Some(true) => "☑",
            Some(false) => "☐",
            None => "⊟",
        };
        row()
            .id("breakpoint-file")
            .group("breakpoint-file")
            .w_full()
            .min_h(px(23.))
            .gap(px(4.))
            .pl(px(5.))
            .pr(px(9.))
            .cursor_pointer()
            .hover(|s| s.hovered(colors))
            .tooltip(move |w, cx| Tooltip::new(relative.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(icon(glyph, 13., colors.sidebar_text))
            .child(
                div()
                    .id("switch-file")
                    .ticked(Role::CheckBox, name(path), state == Some(true))
                    .w(px(18.))
                    .text_center()
                    .child(mark)
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.row_command("debug.toggleBreakpoint", &switched, w, cx);
                    })),
            )
            .child(div().flex_shrink_0().child(name(path)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child(folder),
            )
            .child(
                self.in_row(
                    "remove",
                    tool_button("remove-file", "Remove Breakpoints in File", cx)
                        .size(px(18.))
                        .when(!is_chosen, |s| {
                            s.invisible()
                                .group_hover("breakpoint-file", |s| s.visible())
                        })
                        .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.row_command("debug.removeBreakpoint", &removed, w, cx);
                        })),
                    cx,
                ),
            )
    }

    /// What all breakpoints have in common, whatever is in their row.
    fn point_row(
        &self,
        index: usize,
        row: Row,
        inner: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let is_chosen = self.debug.list.chosen.as_ref() == Some(&row);
        let (left, right, middle) = (row.clone(), row.clone(), row);
        div()
            .id(("breakpoint-row", index))
            .relative()
            .w_full()
            .flex_shrink_0()
            .when(is_chosen, |s| {
                s.chosen(colors).child(in_view(
                    &self.debug.list,
                    self.debug_scroll(Inner::Breakpoints),
                ))
            })
            .child(inner)
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                app.choose_point(left.clone(), w, cx);
                app.open_point_row(&left, event.click_count() > 1, w, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.choose_point(right.clone(), w, cx);
                    let (modes, address) =
                        (app.debug.has_modes(&right), app.debug.has_address(&right));
                    let menu = row_menu(&right, modes, address);
                    menu_key::show("breakpoint", menu, w.mouse_position(), w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.row_command("debug.removeBreakpoint", &middle, w, cx);
                }),
            )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn source_row(
        &self,
        target: &Row,
        (glyph, tone, enabled): (&'static [u8], Tone, bool),
        (file, folder): (String, String),
        place: String,
        [summary, tip]: [String; 2],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (switched, removed) = (target.clone(), target.clone());
        row()
            .id("breakpoint")
            .w_full()
            .min_h(px(23.))
            .gap(px(4.))
            .px(px(9.))
            .cursor_pointer()
            .hover(|s| s.hovered(colors))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(
                self.in_row(
                    "enable",
                    tool_button("enable-breakpoint", enable_title(enabled), cx)
                        .size(px(18.))
                        .child(icon(glyph, 13., tone.color(cx)))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.row_command("debug.toggleBreakpoint", &switched, w, cx);
                        })),
                    cx,
                ),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .when(!enabled, |s| s.text_color(rgb(colors.dim)))
                    .child(row().gap(px(6.)).child(div().truncate().child(file)).when(
                        !folder.is_empty(),
                        |s| {
                            s.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(rgb(colors.dim))
                                    .child(folder),
                            )
                        },
                    ))
                    .when(!summary.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(11.))
                                .truncate()
                                .text_color(rgb(colors.dim))
                                .child(summary),
                        )
                    }),
            )
            .child(place)
            .child(
                self.in_row(
                    "remove",
                    tool_button("remove-breakpoint", "Remove Breakpoint", cx)
                        .size(px(18.))
                        .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.row_command("debug.removeBreakpoint", &removed, w, cx);
                        })),
                    cx,
                ),
            )
    }
}

fn place_words(line: usize, column: Option<usize>) -> String {
    match column {
        Some(column) => format!("line {line}, column {column}"),
        None => format!("line {line}"),
    }
}

fn spoken_point(what: &str, more: &str, enabled: bool) -> String {
    let state = if enabled { "" } else { "disabled" };
    roles::words([what, more, state])
}

pub(super) fn enable_title(enabled: bool) -> &'static str {
    if enabled {
        "Disable Breakpoint"
    } else {
        "Enable Breakpoint"
    }
}
