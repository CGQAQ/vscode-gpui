//! The view with the variables of a notebook, below the breakpoints.
use super::*;
use crate::workbench::notebook::RowCommand;
use gpui::uniform_list;

const ROW: f32 = 22.;
/// Longer lists scroll on their own.
const ROWS: usize = 14;
/// How much of a value a row shows.
const LONGEST: usize = 1024;

impl Workbench {
    pub(super) fn notebook_variables(&self, cx: &mut Context<Self>) -> Option<Div> {
        let state = &self.variables;
        if !state.is_known {
            return None;
        }
        let title = if state.is_repl {
            "REPL Variables"
        } else {
            say("Notebook Variables")
        };
        let header = heading(
            cards::heading(say(title)),
            state.is_closed,
            self.debug_side(),
            cx,
        )
        .id("notebook-variables")
        .named(Role::Button, title)
        .aria_expanded(!state.is_closed)
        .cursor_pointer();
        let shape = parts::Heading {
            id: "notebook-variables".into(),
            side: self.debug_side(),
            open: !state.is_closed,
            list: None,
            toggle: |app: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                app.variables.is_closed = !app.variables.is_closed;
            },
        };
        let header = self.view_heading(shape, header, cx);
        let view = col().w_full().flex_shrink_0().child(header);
        if state.is_closed {
            return Some(view);
        }
        state.is_drawn.set(true);
        let count = state.rows.len();
        let depths = state.rows.iter().map(|row| row.depth).collect();
        let rows = uniform_list(
            "notebook-variable-list",
            count,
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|at| app.notebook_variable(at, cx))
                    .collect()
            }),
        )
        .h(px(ROW * count.min(ROWS) as f32))
        .track_scroll(&state.scroll)
        .with_decoration(self.bars(&state.scroll));
        let list = col()
            .id("notebook-variable-rows")
            .rows(title, count)
            .w_full()
            .key_context("NotebookVariables")
            .on_key_down(cx.listener(|app, event, _, cx| app.variable_key(event, cx)))
            .on_action(cx.listener(|app, action: &RowCommand, _, cx| app.run_variable(action, cx)))
            .when_some(state.list.focus.as_ref(), |s, focus| s.track_focus(focus))
            .child(tree_lines::with_guides(
                rows,
                self.tree_guides(10., depths, state.place()),
            ));
        Some(view.child(list))
    }

    fn notebook_variable(&self, at: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let item = self.variables.rows.get(at)?;
        let is_chosen = self.variables.place() == Some(at);
        let value: String = item.value.chars().take(LONGEST).collect();
        let value = value.replace(['\n', '\r'], " ").trim().to_owned();
        let mut name = item.name.clone();
        if !value.is_empty() {
            name.push(':');
        }
        let mut tip = format!("{name} {value}").trim_end().to_owned();
        if let Some(kind) = &item.kind {
            tip = format!("{tip}\n{kind}");
        }
        let open = item.expands.then_some(item.open);
        let line = row()
            .id(("notebook-variable", at))
            .role(Role::TreeItem)
            .says(roles::words([&*item.name, &value]))
            .branch(item.depth, open)
            .aria_selected(is_chosen)
            .follows(is_chosen, self)
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .w_full()
            .h(px(ROW))
            .pl(px(11. + self.indent_of(item.depth)))
            .pr(px(list_bars::ROOM))
            .gap(px(4.))
            .cursor_pointer()
            .when(is_chosen, |s| s.chosen(colors))
            .when(!is_chosen, |s| s.hover(|s| s.hovered(colors)))
            .child(div().flex_none().w(px(13.)).when(item.expands, |s| {
                let glyph = match item.open {
                    true => icons::CHEVRON_DOWN,
                    false => icons::CHEVRON_RIGHT,
                };
                s.child(icon(glyph, 13., colors.sidebar_text))
            }))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(gpui::relative(0.6))
                    .truncate()
                    .text_color(rgb(colors.link))
                    .child(name),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(fonts::mono(cx))
                    .text_size(px(12.))
                    .child(value),
            )
            .on_click(cx.listener(move |app, _, w, cx| {
                app.choose_variable(at, w, cx);
                let is_open = app.variables.rows.get(at).is_some_and(|row| row.open);
                app.open_variable(at, !is_open);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.choose_variable(at, w, cx);
                    let menu = app.variables.menu(at);
                    if !menu.is_empty() {
                        menu_key::show("variable", menu, w.mouse_position(), w, cx);
                    }
                }),
            );
        Some(line)
    }
}
