//! The breakpoints in Run and Debug.
use super::*;
use crate::workbench::debug::{glyph, list, list::Row, memory_range, tree};
use gpui::ClickEvent;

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
    pub(super) fn points_header(&self, collapsed: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let is_off = self.debug.is_inactive;
        section(2, "BREAKPOINTS", collapsed, cx)
            .child(spacer())
            .pr(px(5.))
            .child(self.header_button(
                "debug.functionAdd",
                "Add Function Breakpoint",
                icons::ADD,
                cx,
            ))
            .when(self.debug.supports_bytes, |s| {
                s.child(
                    self.header_button(
                        memory_range::ADD,
                        "Add Data Breakpoint at Address",
                        self.product_icons
                            .get("watch-expressions-add-data-breakpoint", &MEMORY),
                        cx,
                    ),
                )
            })
            .child(
                self.header_button(
                    "workbench.debug.viewlet.action.toggleBreakpointsActivatedAction",
                    "Toggle Activate Breakpoints",
                    &ACTIVATE,
                    cx,
                )
                .when(is_off, |s| s.chosen(colors)),
            )
            .child(
                self.header_button(
                    "workbench.debug.viewlet.action.toggleBreakpointsPresentation",
                    "Toggle Breakpoints View Presentation",
                    self.product_icons.get("list-tree", &PRESENTATION),
                    cx,
                )
                .when(self.debug.is_tree, |s| s.chosen(colors)),
            )
            .child(self.header_button(
                "workbench.debug.viewlet.action.removeAllBreakpoints",
                "Remove All Breakpoints",
                icons::close_all(),
                cx,
            ))
    }

    pub(super) fn point_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut list = col()
            .id("breakpoint-list")
            .w_full()
            .flex_shrink_0()
            .key_context("Breakpoints")
            .on_key_down(cx.listener(|app, event, w, cx| app.point_list_key(event, w, cx)))
            .when_some(self.debug.list.focus.as_ref(), |s, focus| {
                s.track_focus(focus)
            });
        let mut index = 0;
        let mut add = |list: Stateful<Div>, row, inner, cx: &mut Context<Self>| {
            index += 1;
            list.child(self.point_row(index, row, inner, cx))
        };
        for (i, point) in self.debug.exceptions.iter().enumerate() {
            let row = Row::Exception(point.filter.clone());
            let mode = self.debug.mode_label(point.mode.as_deref());
            list = add(list, row, Self::exception_row(i, point, mode, cx), cx);
        }
        for (i, point) in self.debug.functions.iter().enumerate() {
            let row = Row::Function(point.id.clone());
            let inner = Self::function_row(i, point, self.debug.is_inactive, cx);
            list = add(list, row, inner, cx);
        }
        for (i, point) in self.debug.data.iter().enumerate() {
            let row = Row::Data(point.id.clone());
            let inner = Self::data_row(i, point, self.debug.is_inactive, cx);
            list = add(list, row, inner, cx);
        }
        for point in &self.debug.instructions {
            let row = Row::Instruction(point.id.clone());
            list = add(list, row, self.instruction_point(point, cx), cx);
        }
        for point in &self.debug.generated {
            let row = Row::Generated(point.id.clone());
            let mut summary = point.binding.summary();
            if point.requested != point.binding.line {
                if !summary.is_empty() {
                    summary.push_str(" · ");
                }
                summary.push_str(&format!("Requested line {}", point.requested));
            }
            let binding = &point.binding;
            let works = binding.enabled && binding.verified != Some(false);
            let inner = self.source_row(
                &row,
                (binding.glyph(), works, binding.enabled),
                point.title.clone(),
                badge(
                    self.debug.mode_label(binding.mode.as_deref()),
                    binding.line.to_string(),
                ),
                summary,
                format!("Debug source · {}:{}", point.title, binding.line),
                cx,
            );
            list = add(list, row, inner, cx);
        }
        for row in self.debug.file_rows() {
            let point = match &row {
                Row::File(path) => {
                    let inner = self.file_row(path, cx);
                    list = add(list, row, inner, cx);
                    continue;
                }
                Row::Source(id) => self.debug.point(id),
                _ => None,
            };
            let Some(point) = point else {
                continue;
            };
            let (marker, works) = point.mark(self.debug.is_inactive);
            let place = match point.column {
                Some(column) => format!("{}:{column}", point.line),
                None => point.line.to_string(),
            };
            let place = badge(self.debug.mode_label(point.mode.as_deref()), place);
            let title = match self.debug.is_tree {
                true => self.point_text(point, cx),
                false => name(&point.path),
            };
            let mut summary = point.summary();
            if let Some(other) = point
                .triggered_by
                .as_deref()
                .and_then(|id| self.debug.point(id))
            {
                if !summary.is_empty() {
                    summary.push_str(" · ");
                }
                summary.push_str(&format!("After {}:{}", name(&other.path), other.line));
            }
            let help = if summary.is_empty() {
                point.path.display().to_string()
            } else {
                format!("{}\n{summary}", point.path.display())
            };
            let is_tree = self.debug.is_tree;
            let inner = self.source_row(
                &row,
                (glyph(marker), works, point.enabled),
                title,
                place,
                summary,
                help,
                cx,
            );
            list = add(list, row, inner.when(is_tree, |s| s.pl(px(28.))), cx);
        }
        list
    }

    /// The row above the breakpoints of a file.
    fn file_row(&self, path: &Path, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let is_open = self.debug.is_open(path);
        let state = tree::state(&self.debug.points_in(path));
        let relative = self.workspace.project.relative(path).display().to_string();
        let folder = (Path::new(&relative).parent())
            .map(|parent| parent.display().to_string())
            .unwrap_or_default();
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
                tool_button("remove-file", "Remove Breakpoints in File", cx)
                    .size(px(18.))
                    .invisible()
                    .group_hover("breakpoint-file", |s| s.visible())
                    .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.row_command("debug.removeBreakpoint", &removed, w, cx);
                    })),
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
                s.chosen(colors)
                    .child(in_view(&self.debug.list, &self.debug.scroll))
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
        (glyph, works, enabled): (&'static [u8], bool, bool),
        file: String,
        place: String,
        summary: String,
        help: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let color = if works && !self.debug.is_inactive {
            0xf14c4c
        } else {
            colors.dim
        };
        let (switched, removed) = (target.clone(), target.clone());
        row()
            .id("breakpoint")
            .w_full()
            .min_h(px(23.))
            .gap(px(4.))
            .px(px(9.))
            .cursor_pointer()
            .hover(|s| s.hovered(colors))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(
                tool_button("enable-breakpoint", enable_title(enabled), cx)
                    .size(px(18.))
                    .child(icon(glyph, 13., color))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.row_command("debug.toggleBreakpoint", &switched, w, cx);
                    })),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .when(!enabled, |s| s.text_color(rgb(colors.dim)))
                    .child(div().truncate().child(file))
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
                tool_button("remove-breakpoint", "Remove Breakpoint", cx)
                    .size(px(18.))
                    .child(icon(icons::CLOSE, 14., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.row_command("debug.removeBreakpoint", &removed, w, cx);
                    })),
            )
    }
}

pub(super) fn enable_title(enabled: bool) -> &'static str {
    if enabled {
        "Disable Breakpoint"
    } else {
        "Enable Breakpoint"
    }
}
