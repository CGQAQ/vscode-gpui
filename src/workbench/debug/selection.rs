//! Text of the editor goes to Watch and to the debug console.
use super::*;

const TO_CONSOLE: &str = "editor.debug.action.selectionToRepl";
const TO_WATCH: &str = "editor.debug.action.selectionToWatch";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, TO_CONSOLE | TO_WATCH)
}

pub(super) fn menu(menu: NativeMenu) -> NativeMenu {
    menu.menu("Evaluate in Debug Console", Box::new(Cmd(TO_CONSOLE)))
        .menu("Add to Watch", Box::new(Cmd(TO_WATCH)))
}

impl Workbench {
    pub(super) fn selection_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.debug.status == Status::Idle {
            self.message(
                "info",
                "Start debugging to evaluate text of the editor.",
                cx,
            );
            return;
        }
        let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor) else {
            self.message("info", "Open an editor and select text first.", cx);
            return;
        };
        let state = editor.read(cx);
        let selected = state.selected_text().to_string();
        let row = state.cursor_position().line as usize;
        let line = state.text().slice_line(row).to_string();
        if id == TO_CONSOLE {
            let text = if selected.is_empty() {
                line.trim()
            } else {
                &selected
            };
            self.evaluate_in_console(text, window, cx);
        } else if !selected.is_empty() {
            self.watch_text(&selected, window, cx);
        } else if let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc)
            && doc.path.is_some()
        {
            // An extension knows which text around the cursor is an expression.
            let position = doc.current_selection(cx).1;
            self.send(
                json!({"type":"language","feature":"watchExpression","path":doc.path,
                "version":doc.version,"position":position}),
            );
        } else {
            self.message("info", "Select the text to watch first.", cx);
        }
    }

    pub(super) fn watch_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.require_trust(cx) {
            self.bring_inner(Inner::Watch, window, cx);
            self.add_watch(text, cx);
        }
    }
}
