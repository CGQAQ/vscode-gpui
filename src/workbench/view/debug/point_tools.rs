//! The menu and the buttons of a breakpoint. The table has both.
use super::*;
use crate::workbench::{
    debug::list::{EDIT as CONDITION, REMOVE, Row},
    menus::{
        items::{Fact, Facts, flag},
        rows::tools,
    },
};

const MENU: &str = "DebugBreakpointsContext";
const IN_FILE: &str = "Remove Breakpoints in File";

/// Whether the list can ask for a condition. A line in the source of a program
/// has that in the menu beside the line. A file has none.
fn has_condition(row: &Row) -> bool {
    matches!(
        row,
        Row::Source(_) | Row::Function(_) | Row::Data(_) | Row::Exception(_)
    )
}

impl Workbench {
    fn point_facts(&self, row: &Row) -> [Fact; 2] {
        [
            ("breakpointItemType", row.kind().into()),
            (
                "breakpointSupportsCondition",
                flag(self.debug.takes_condition(row)),
            ),
        ]
    }

    pub(super) fn list_menu(&self, row: &Row, w: &Window, cx: &gpui::App) -> NativeMenu {
        let edits = has_condition(row);
        let menu = RowMenu::new(MENU).with(self.point_facts(row)).act(
            move |id| -> Option<Box<dyn gpui::Action>> {
                (edits || id != CONDITION).then(|| Box::new(Cmd(id)) as _)
            },
        );
        let menu = match row {
            Row::File(_) => menu.rename("Remove Breakpoint", IN_FILE),
            _ => menu,
        };
        self.menu_of(menu, None, w, cx)
    }

    /// The buttons at the end of a row. They come with the pointer.
    pub(super) fn point_buttons(&self, row: &Row, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let colors = theme::palette(cx);
        let is_chosen = self.debug.list.chosen.as_ref() == Some(row);
        let facts = Facts::default().with(self.point_facts(row));
        let mut buttons = vec![];
        for tool in tools(MENU, &facts) {
            let id = tool.id;
            if id == CONDITION && !has_condition(row) {
                continue;
            }
            let (title, glyph) = match (id, row) {
                (REMOVE, Row::File(_)) => (IN_FILE, icons::CLOSE),
                (REMOVE, _) => (tool.title, icons::CLOSE),
                _ => (tool.title, EDIT),
            };
            let button = tool_button(id, title, cx)
                .size(px(18.))
                .child(icon(glyph, 14., colors.sidebar_text))
                .when(!is_chosen, |s| {
                    s.invisible().group_hover("breakpoint", |s| s.visible())
                });
            if !tool.enabled {
                let button = button.opacity(0.5).cursor_default();
                buttons.push(button.on_click(|_, _, cx| cx.stop_propagation()));
                continue;
            }
            let row = row.clone();
            let button = button.on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                match &row {
                    // VS Code asks which of both.
                    Row::Function(name) if id == CONDITION => {
                        app.open_menu("breakpoint", function_menu(name), w, cx);
                    }
                    _ => app.row_command(id, &row, w, cx),
                }
            }));
            buttons.push(self.in_row(id, button, cx));
        }
        buttons
    }
}
