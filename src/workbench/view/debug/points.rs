//! The breakpoints in Run and Debug.
use super::*;
use crate::workbench::debug::{glyph, list::Row};
use gpui::{ClickEvent, canvas};
use gpui_kit::component::native_menu::NativeMenu;

static ACTIVATE: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea97}').unwrap());

/// The entries for one breakpoint, and then the ones for all of them.
fn row_menu(row: &Row) -> NativeMenu {
    let edits: &[(&str, &'static str)] = match row {
        Row::Function(_) => &[
            ("Edit Function Condition…", "debug.editFunctionBreakpoint"),
            ("Edit Hit Count…", "debug.editFunctionBreakpointHitCount"),
        ],
        Row::Data(_) => &[
            ("Edit Condition…", "debug.editBreakpoint"),
            ("Edit Hit Count…", "debug.editFunctionBreakpointHitCount"),
        ],
        Row::Source(_) | Row::Exception(_) => &[("Edit Condition…", "debug.editBreakpoint")],
        Row::Generated(_) => &[],
    };
    let mut menu = NativeMenu::new();
    let mut groups = vec![edits];
    if !matches!(row, Row::Exception(_)) {
        groups.push(&[
            ("Remove Breakpoint", "debug.removeBreakpoint"),
            (
                "Remove All Breakpoints",
                "workbench.debug.viewlet.action.removeAllBreakpoints",
            ),
        ]);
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
        let button =
            |id: &'static str, title: &'static str, glyph: &[u8], cx: &mut Context<Self>| {
                tool_button(id, title, cx)
                    .size(px(19.))
                    .child(icon(glyph, 14., colors.sidebar_text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.command(&Cmd(id), w, cx);
                    }))
            };
        section(2, "BREAKPOINTS", collapsed, cx)
            .child(spacer())
            .pr(px(5.))
            .child(button(
                "debug.functionAdd",
                "Add Function Breakpoint",
                icons::ADD,
                cx,
            ))
            .child(
                button(
                    "workbench.debug.viewlet.action.toggleBreakpointsActivatedAction",
                    "Toggle Activate Breakpoints",
                    &ACTIVATE,
                    cx,
                )
                .when(is_off, |s| s.bg(rgb(colors.selected))),
            )
            .child(button(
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
            list = add(list, row, Self::exception_row(i, point, cx), cx);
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
                binding.line.to_string(),
                summary,
                format!("Debug source · {}:{}", point.title, binding.line),
                cx,
            );
            list = add(list, row, inner, cx);
        }
        for point in &self.debug.points {
            let row = Row::Source(point.id.clone());
            let (marker, works) = point.mark(self.debug.is_inactive);
            let place = match point.column {
                Some(column) => format!("{}:{column}", point.line),
                None => point.line.to_string(),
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
            let inner = self.source_row(
                &row,
                (glyph(marker), works, point.enabled),
                name(&point.path),
                place,
                summary,
                help,
                cx,
            );
            list = add(list, row, inner, cx);
        }
        list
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
                let (reveal, scroll) = (self.debug.list.reveal.clone(), self.debug.scroll.clone());
                s.bg(rgb(colors.selected)).child(
                    canvas(
                        move |bounds, w, _| {
                            let view = scroll.bounds();
                            let above = view.top() - bounds.top();
                            let below = bounds.bottom() - view.bottom();
                            if reveal.take() && (above > px(0.) || below > px(0.)) {
                                let mut offset = scroll.offset();
                                offset.y += if above > px(0.) { above } else { -below };
                                scroll.set_offset(offset);
                                w.request_animation_frame();
                            }
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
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
                    row_menu(&right).show(w.mouse_position(), w, cx);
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
    fn source_row(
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
            .hover(|s| s.bg(rgb(colors.hover)))
            .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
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
