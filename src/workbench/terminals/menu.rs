//! What a terminal cannot do without the workbench: its menu, and a setting
//! that a question changes.
use super::*;
use crate::terminal::Wish;
use gpui_kit::component::native_menu::NativeMenu;

impl Workbench {
    pub(super) fn serve_terminal(
        &self,
        id: Id,
        term: &Entity<Terminal>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        cx.subscribe_in(term, w, move |app, _, wish: &Wish, w, cx| match wish {
            Wish::Menu(at) => app.terminal_menu(id, cx).show(*at, w, cx),
            Wish::NoWarning => {
                let key = "terminal.integrated.enableMultiLinePasteWarning";
                if let Err(error) = app.write_preference(false, key, json!("never"), cx) {
                    app.message("warn", format!("Could not save the choice. {error:#}"), cx);
                }
            }
        })
    }

    pub(in crate::workbench) fn terminal_menu(&self, id: Id, cx: &gpui::App) -> NativeMenu {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return NativeMenu::new();
        };
        let run = |id| Box::new(Cmd(id));
        let mut menu = NativeMenu::new();
        if !self.terminals.layout.contains(id) {
            menu = menu
                .menu("New Terminal", run("terminalNew"))
                .menu("Split Terminal", run("workbench.action.terminal.split"))
                .separator();
        }
        let selected = pane.terminal.read(cx).has_selection();
        menu.menu_with_disabled(
            "Copy",
            !selected,
            run("workbench.action.terminal.copySelection"),
        )
        .menu("Paste", run("workbench.action.terminal.paste"))
        .menu("Select All", run("workbench.action.terminal.selectAll"))
        .separator()
        .menu("Clear", run("workbench.action.terminal.clear"))
        .separator()
        .menu("Kill Terminal", run("workbench.action.terminal.kill"))
    }
}
