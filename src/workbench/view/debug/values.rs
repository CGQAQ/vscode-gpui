//! The rows of Variables and Watch.
use super::*;
use crate::workbench::debug::{
    VARIABLES, WATCH, memory as bytes,
    values::{Pane, Trail, ValueRow},
};
use crate::workbench::list_commands::{List, ROW};
use crate::workbench::menus::{items::Facts, rows::tools};
use crate::workbench::view::shown_rows::shown_rows;
use gpui::{ClickEvent, IntoElement as _, StyledText};
use std::ops::Range;

/// How long the menu waits for a debugger, in milliseconds.
const ANSWER: u64 = 2000;

static EYE: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea70}').unwrap());
static BYTES: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eae8}').unwrap());

/// What extensions add to this row.
fn spot_of(pane: Pane, row: &ValueRow, context: Option<&String>) -> MenuSpot {
    let mut target = json!({"context":context, "parent":row.parent, "index":row.index});
    match pane {
        Pane::Variables => MenuSpot::new("debug/variables/context", row.item.menu, target),
        Pane::Watch => {
            if row.parent.is_none() {
                target["expression"] = json!(row.item.name);
            }
            MenuSpot::new("debug/watch/context", row.item.watch_menu, target)
        }
    }
}

/// The color of a value by its type, or by how it looks.
pub(in crate::workbench::view) fn color_of(kind: Option<&str>, value: &str) -> &'static str {
    let (first, last) = (value.chars().next(), value.chars().last());
    let is_text = value.len() > 1 && first == last && matches!(first, Some('"' | '\''));
    match kind {
        Some("number") => "debugTokenExpression.number",
        Some("boolean") => "debugTokenExpression.boolean",
        Some("string") => "debugTokenExpression.string",
        _ if is_number(value) => "debugTokenExpression.number",
        _ if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false") => {
            "debugTokenExpression.boolean"
        }
        _ if is_text => "debugTokenExpression.string",
        _ => "debugTokenExpression.value",
    }
}

/// Whether JavaScript reads the text as a number.
fn is_number(text: &str) -> bool {
    let text = text.trim();
    let whole = text.get(..2).and_then(|start| {
        let base = match start {
            "0x" | "0X" => 16,
            "0o" | "0O" => 8,
            "0b" | "0B" => 2,
            _ => return None,
        };
        let digits = &text[2..];
        Some(!digits.is_empty() && digits.chars().all(|c| c.is_digit(base)))
    });
    whole.unwrap_or_else(|| {
        let has_word = |c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E');
        text.trim_start_matches(['+', '-']) == "Infinity"
            || !text.contains(has_word) && text.parse::<f64>().is_ok()
    })
}

impl Workbench {
    pub(in crate::workbench::view) fn value_list(&self, pane: Pane, cx: &mut Context<Self>) -> Div {
        let list = List::Values(pane);
        let (id, context) = match pane {
            Pane::Variables => ("variable-list", "Variables"),
            Pane::Watch => ("watch-list", "Watch"),
        };
        let rows = self.debug.shown_values(pane);
        let count = rows.len();
        let depths = rows.iter().map(|row| row.trail.len() - 1).collect();
        let chosen = self.debug.tree(pane).list.chosen.as_ref();
        let at = (rows.iter()).position(|row| Some(&row.trail) == chosen);
        let lines = self.tree_guides(10., depths, at);
        let lines = lines.map(|lines| lines.draw(0..count, px(ROW), cx));
        let rows = cx.processor(move |app: &mut Self, shown: Range<usize>, _, cx| {
            let rows = app.debug.shown_values(pane);
            let made = shown.filter_map(|at| {
                let row = app.value_row(pane, at, rows.get(at)?, cx);
                Some(row.into_any_element())
            });
            made.collect()
        });
        let scroll = self.debug_scroll(match pane {
            Pane::Variables => Inner::Variables,
            Pane::Watch => Inner::Watch,
        });
        let own = &self.debug.tree(pane).list;
        let rows = col()
            .id(id)
            .rows(context, count)
            .group(tree_lines::GROUP)
            .relative()
            .w_full()
            .flex_shrink_0()
            .key_context(context)
            .on_key_down(cx.listener(move |app, event, w, cx| {
                app.value_list_key(pane, event, w, cx);
            }))
            .when_some(self.debug.tree(pane).list.focus.as_ref(), |s, focus| {
                s.track_focus(focus)
            })
            .child(shown_rows(count, px(ROW), rows))
            .when(at.is_some(), |s| s.child(row_in_view(own, scroll, at)))
            .children(lines.into_iter().flatten());
        self.with_field(list, rows, cx)
    }

    pub(in crate::workbench::view) fn shows_types(&self) -> bool {
        self.settings.get("debug.showVariableTypes", "") == true
    }

    /// The name, the type if it is wanted, and the value.
    pub(in crate::workbench::view) fn value_text(
        &self,
        item: &host::debug::Variable,
        list: Option<List>,
        surface: u32,
        cx: &gpui::App,
    ) -> [Stateful<Div>; 3] {
        let shows_type = self.shows_types();
        let kind = item.kind.as_ref().filter(|_| shows_type);
        let part = |id: &'static str| div().id(id).min_w_0().truncate();
        let color = |name| rgb(theme::named(cx, name, surface));
        // A search looks at the name and the value together.
        let said = item.label();
        let marks = |start, text: &str| {
            list.map(|list| self.part_runs(list, &said, start, text, cx))
                .unwrap_or_default()
        };
        let name = match kind {
            _ if item.name.is_empty() || item.value.is_empty() => item.name.clone(),
            Some(_) => format!("{}:", item.name),
            None => format!("{} =", item.name),
        };
        let after = match item.name.chars().count() {
            0 => 0,
            count => count + 2,
        };
        let look = match item.failed {
            true => "debugTokenExpression.error",
            false => color_of(item.kind.as_deref(), &item.value),
        };
        [
            part("name")
                .flex_shrink_0()
                .max_w(gpui::relative(0.6))
                .text_color(color("debugTokenExpression.name"))
                .child(StyledText::new(name).with_highlights(marks(0, &item.name))),
            part("type")
                .text_color(color("debugTokenExpression.type"))
                .when_some(kind, |s, kind| s.child(format!("{kind} ="))),
            part("value").text_color(color(look)).child(
                StyledText::new(item.value.clone()).with_highlights(marks(after, &item.value)),
            ),
        ]
    }

    fn value_row(
        &self,
        pane: Pane,
        index: usize,
        row_: &ValueRow,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let ValueRow {
            trail,
            parent,
            item,
            is_open,
            ..
        } = row_;
        let (parent, expands) = (*parent, item.expands());
        let mut tip = item.name.clone();
        if !item.value.is_empty() {
            tip = format!("{tip}: {}", item.value);
        }
        if let Some(kind) = &item.kind {
            tip = format!("{tip}\n{kind}");
        }
        let list = &self.debug.tree(pane).list;
        let is_chosen = list.chosen.as_ref() == Some(trail);
        let [name, kind, value] =
            self.value_text(item, Some(List::Values(pane)), colors.sidebar, cx);
        let value = value.font_family(fonts::mono(cx)).text_size(px(12.));
        let has_kind = item.kind.is_some() && self.shows_types();
        let click = trail.clone();
        let menu = trail.clone();
        let bar = match pane {
            Pane::Variables => "variable",
            Pane::Watch => "watch",
        };
        let bar = self.row_buttons(bar, list.focus.as_ref().filter(|_| is_chosen), trail);
        let mut line = row()
            .id(("variable", index))
            .role(Role::TreeItem)
            .says(roles::words([&*item.name, &item.value]))
            .branch(trail.len() - 1, expands.then_some(*is_open))
            .aria_position_in_set(index)
            .follows(is_chosen, self)
            .group("debug-value")
            .relative()
            .w_full()
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .pl(px(11. + self.indent_of(trail.len() - 1)))
            .pr(px(list_bars::ROOM))
            .gap(px(4.))
            .h(px(ROW))
            .flex_shrink_0()
            .cursor_pointer()
            .when(is_chosen, |s| s.chosen(colors))
            .when(!is_chosen, |s| s.hover(|s| s.hovered(colors)))
            // Names line up, with an arrow before them or not.
            .child(div().flex_none().w(px(13.)).when(expands, |s| {
                let glyph = match is_open {
                    true => icons::CHEVRON_DOWN,
                    false => icons::CHEVRON_RIGHT,
                };
                s.child(icon(glyph, 13., colors.sidebar_text))
            }))
            .child(name)
            .when(has_kind, |s| s.child(kind))
            .child(value)
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                app.click_value(pane, &click, event.click_count(), w, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.choose_value(pane, menu.clone(), w, cx);
                    let rows = app.debug.value_rows(pane);
                    if let Some(row) = rows.iter().find(|row| row.trail == menu)
                        && let Some(menu) = app.debug.value_menu(pane, row)
                    {
                        let spot = spot_of(pane, row, app.debug.context.as_ref());
                        let asks = app.debug.data_target(row.parent, row.item).is_some();
                        app.show_value_menu(menu, spot, asks, w, cx);
                    }
                }),
            );
        if item.lazy
            && let Some(parent) = parent
        {
            let place = row_.index;
            let button = tool_button("show-lazy", "Click to expand", cx)
                .size(px(17.))
                .child(icon(&EYE, 15., colors.sidebar_text))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.show_lazy(parent, place);
                }));
            line = line.child(self.in_row("lazy", button, cx));
        }
        // The buttons cover the end of the text only while they are visible.
        let buttons = row()
            .absolute()
            .top_0()
            .right_0()
            .h_full()
            .pl(px(4.))
            .pr(px(list_bars::ROOM))
            .gap(px(4.))
            .when(!is_chosen, |s| {
                s.invisible().group_hover("debug-value", |s| s.visible())
            })
            .bg(rgb(match is_chosen {
                true => colors.selected,
                false => colors.hover,
            }))
            .children(self.value_buttons(pane, row_, cx));
        let line = bar.close(line.child(buttons), cx);
        match pane {
            Pane::Variables => line,
            Pane::Watch => self.drag_watch(line, trail, cx),
        }
    }

    /// What a pointer over the row brings up.
    fn value_buttons(
        &self,
        pane: Pane,
        row: &ValueRow,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let colors = theme::palette(cx);
        let item = row.item;
        let button = |id: &'static str, title: &'static str, glyph: &[u8], cx: &gpui::App| {
            tool_button(id, title, cx)
                .size(px(17.))
                .child(icon(glyph, 15., colors.sidebar_text))
        };
        let act = |button: Stateful<Div>, action, handle, cx: &mut Context<Self>| {
            button.on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.variable_action(action, handle);
            }))
        };
        // A button works on its own row, whichever one was chosen before.
        let run = |button: Stateful<Div>, id, cx: &mut Context<Self>| {
            let trail = row.trail.clone();
            button.on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.choose_value(pane, trail.clone(), w, cx);
                app.command(&Cmd(id), w, cx);
            }))
        };
        let mut buttons = vec![];
        if let Some(handle) = item.visualizer {
            let button = button("visualize", "Visualize Variable…", icons::PREVIEW, cx);
            buttons.push(act(button, "visualize", handle, cx));
        }
        if let Some(handle) = item.visualization
            && row.parent.is_some_and(|parent| parent > 0)
        {
            let title = "Show Original Variable";
            let button = button("reset-visualization", title, icons::ARROW_LEFT, cx);
            buttons.push(act(button, "resetVisualization", handle, cx));
        }
        let reach = |(ix, button)| self.in_row(ix, button, cx);
        let mut buttons: Vec<_> = buttons.into_iter().enumerate().map(reach).collect();
        let name = match pane {
            Pane::Variables => VARIABLES,
            Pane::Watch => WATCH,
        };
        let facts = Facts::default().with(self.debug.value_facts(row));
        let mut own = vec![];
        for tool in tools(name, &facts).into_iter().filter(|tool| tool.enabled) {
            let glyph = match tool.id {
                bytes::VIEW => self.product_icons.get("debug-inspect-memory", &BYTES),
                _ => icons::CLOSE,
            };
            let button = run(button(tool.id, tool.title, glyph, cx), tool.id, cx);
            own.push((tool.order, self.in_row(tool.id, button, cx)));
        }
        let spot = spot_of(pane, row, self.debug.context.as_ref());
        buttons.extend(between(own, self.spot_tools(&spot, "debug-value", cx)));
        buttons
    }

    /// The program says for which kinds of access it can stop at a value. The
    /// menu waits for that if `asks`.
    fn show_value_menu(
        &mut self,
        menu: RowMenu,
        spot: MenuSpot,
        asks: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = w.mouse_position();
        if asks {
            return self.ask_first("value", menu, spot, (at, ANSWER), w, cx);
        }
        let menu = self.menu_of(menu, Some(&spot), w, cx);
        if !menu.is_empty() {
            menu_key::show("value", menu, at, w, cx);
        }
    }

    /// One click opens or closes the value, two clicks change it.
    fn click_value(
        &mut self,
        pane: Pane,
        trail: &Trail,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_value(pane, trail.clone(), window, cx);
        let rows = self.debug.value_rows(pane);
        let Some(row) = rows.iter().find(|row| row.trail == *trail) else {
            return;
        };
        let edit = match pane {
            Pane::Watch if row.parent.is_none() => Some("debug.renameWatchExpression"),
            Pane::Watch if row.item.editable => Some("debug.setWatchExpression"),
            Pane::Variables if row.item.editable => Some("debug.setVariable"),
            _ => None,
        };
        match edit.filter(|_| clicks == 2) {
            Some(id) => self.command(&Cmd(id), window, cx),
            None => self.toggle_value(pane, trail, cx),
        }
    }
}
