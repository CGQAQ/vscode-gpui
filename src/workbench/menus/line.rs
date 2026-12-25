//! The menu beside a line: its tests and breakpoints, and below them what
//! extensions add for that line.
use super::*;
use gpui_kit::component::input::RopeExt;

pub(super) struct Request {
    id: u64,
    line: usize,
    tab: Value,
    position: Pointer,
    menu: NativeMenu,
    _fallback: Task<()>,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct LineCommand {
    tab: String,
    line: usize,
    command: String,
}

impl Workbench {
    /// Whether extensions add something to the menu beside a line.
    pub(in crate::workbench) fn has_line_menu(&self) -> bool {
        (self.contributions.menus()).is_some_and(|menus| menus.lines)
    }

    /// Shows a menu beside a line of the active editor.
    pub(in crate::workbench) fn show_line_menu(
        &mut self,
        menu: NativeMenu,
        line: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = self.tests_menu_here(line).then(menu);
        let position = w.mouse_position();
        let tab = self.has_line_menu();
        let Some(tab) = tab.then(|| self.tab_context(self.active, cx)).flatten() else {
            return menu.show(position, w, cx);
        };
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        self.send(json!({"type":"lineMenu", "id":id, "tab":tab, "line":line}));
        // If the Node process is busy, the breakpoints still come promptly.
        let fallback = cx.spawn_in(w, async move |app, cx| {
            let wait = Duration::from_millis(400);
            cx.background_executor().timer(wait).await;
            let _ = app.update_here(cx, |app, w, cx| app.line_reply(id, &[], w, cx));
        });
        self.contributions.line = Some(Request {
            id,
            line,
            tab,
            position,
            menu,
            _fallback: fallback,
        });
    }

    pub(in crate::workbench) fn line_reply(
        &mut self,
        id: u64,
        items: &[MenuEntry],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = (self.contributions.line).take_if(|request| request.id == id);
        let Some(request) = request else {
            return;
        };
        // Another editor can be active by now.
        if self.tab_context(self.active, cx).as_ref() != Some(&request.tab) {
            return;
        }
        let command = |id: &str| LineCommand {
            tab: self.tabs[self.active].tab_id(),
            line: request.line,
            command: id.into(),
        };
        let mut menu = request.menu;
        if !menu.is_empty() {
            menu = menu.separator();
        }
        let menu = Contributions::add_to_menu(menu, items, 1, &|item, id| {
            (item.title.clone(), Box::new(command(id)))
        });
        if !menu.is_empty() {
            menu.show(request.position, w, cx);
        }
    }

    pub(in crate::workbench) fn run_line_command(
        &mut self,
        action: &LineCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The menu can outlive the tab.
        let ix = self.tabs.iter().position(|tab| tab.tab_id() == action.tab);
        if let Some(tab) = ix.and_then(|ix| self.tab_context(ix, cx)) {
            self.send(json!({
                "type":"lineCommand", "command":action.command, "tab":tab, "line":action.line
            }));
        }
    }

    /// A right click on a number selects its line, unless something is
    /// selected there.
    pub(in crate::workbench) fn select_for_menu(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(editor) = self
            .tabs
            .get(self.active)
            .and_then(Tab::source_editor)
            .cloned()
        else {
            return;
        };
        editor.update(cx, |state, cx| {
            let text = state.text();
            if row >= text.lines_len() {
                return;
            }
            let line = text.line_start_offset(row)..text.line_end_offset(row);
            let touches = |range: &std::ops::Range<usize>| {
                !range.is_empty() && range.start <= line.end && range.end >= line.start
            };
            if !state.selections().iter().any(|(range, _)| touches(range)) {
                state.set_selected_range(line, cx);
            }
        });
    }
}
