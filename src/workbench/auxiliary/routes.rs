//! Which window a command works in. The main window has the views, and so far
//! every file with its questions. Commands for the tabs and groups in front
//! belong to the window that shows them.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// The window where the keys were pressed.
    Here,
    /// The window with the active editor.
    Front,
    /// The main window, which comes to the front.
    Main,
    /// The main window, without showing it.
    Quiet,
}

/// Terminal commands about the panel, or that open something else than a
/// question.
fn in_main(name: &str) -> bool {
    let list = name.starts_with("focus") && name != "focusFind";
    list || name.ends_with("ActiveTab")
        || matches!(
            name,
            "attachToSession"
                | "configureSuggestSettings"
                | "join"
                | "moveToEditor"
                | "moveToTerminalPanel"
                | "openSettings"
                | "searchWorkspace"
                | "showEnvironmentContributions"
                | "switchTerminal"
        )
}

/// Commands for the page in front, or for what has the keyboard in it.
fn about_page(id: &str) -> bool {
    id.starts_with("imagePreview.")
        || media::search::handles(id)
        || details::find::handles(id)
        || settings::commands::about_page(id)
        || menus::shortcuts::handles(id)
}

/// Commands for pages that open beside the active editor.
fn opens_page(id: &str) -> bool {
    matches!(
        id,
        "settings" | settings::files::PAGE | menus::shortcuts::OPEN | profiles::MANAGE
    )
}

/// `panel` says that commands for terminals mean one of the panel.
fn place(id: &str, panel: bool) -> Place {
    if let Some(name) = id.strip_prefix("workbench.action.terminal.") {
        return match name {
            _ if in_main(name) || panel => Place::Main,
            _ => Place::Front,
        };
    }
    let here = about_frame(id)
        || id == frame::FULL_SCREEN
        || frame::on_top::handles(id)
        || id == windows::CLOSE
        || id == "more"
        || quick_access::keys::list_only(id)
        || id.starts_with("list.")
        || Workbench::opens_quick(id)
        || window_focus::handles(id);
    if here {
        return Place::Here;
    }
    let front = about_page(id)
        || opens_page(id)
        || matches!(id, "close" | "next" | "previous")
        || id.starts_with("group.")
        || linked::is_split(id)
        || closing::handles(id)
        || editor_switch::handles(id)
        || group_navigation::handles(id)
        || group_sizing::handles(id)
        || group_merge::handles(id)
        || tab_moves::handles(id)
        || detached::handles(id)
        || id == "terminalNew"
        || id == terminals::editor::NEW
        || id == terminals::editor::SIDE;
    if front {
        return Place::Front;
    }
    let quiet = id == "autoSave"
        || frame::handles(id)
        || matches!(
            id,
            terminals::ZOOM_IN | terminals::ZOOM_OUT | terminals::ZOOM_RESET
        );
    if quiet { Place::Quiet } else { Place::Main }
}

impl Workbench {
    /// Run a command in the window that it belongs to. False if that is this
    /// one, so that it goes on here.
    pub(in crate::workbench) fn runs_elsewhere(
        &mut self,
        cmd: &Cmd,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let here = self.number_of(w);
        if here.is_none() && !self.auxiliary.busy() {
            return false;
        }
        let front = self.groups.front_window();
        let panel = self.terminals.panel_focused && here.is_none();
        let place = place(cmd.0, panel);
        let wanted = match place {
            Place::Here => return here.is_some_and(|id| self.frame_of(id, cmd.0, w, cx)),
            Place::Front => front,
            Place::Main | Place::Quiet => MAIN,
        };
        if wanted == here.unwrap_or(MAIN) || self.handle_of(wanted, cx.entity_id()).is_none() {
            return false;
        }
        let cmd = cmd.clone();
        self.run_in(wanted, place == Place::Main, cx, move |app, w, cx| {
            app.command(&cmd, w, cx);
        });
        true
    }

    /// Commands about the frame of another window. False for those that work
    /// the same way in every window.
    fn frame_of(&mut self, id: u64, cmd: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        match cmd {
            windows::CLOSE => self.leave_window(id, false, w, cx),
            frame::FULL_SCREEN => w.toggle_fullscreen(),
            window_focus::MAIN => self.run_in(MAIN, true, cx, |app, w, cx| {
                app.main_window_activated(w, cx);
            }),
            cmd if frame::on_top::handles(cmd) => {
                let done = window::follow(cx.weak_entity(), id);
                if let Err(error) = frame::on_top::command(cmd, w, cx, done) {
                    self.message("error", format!("{error:#}"), cx);
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Place::*, place};

    #[test]
    fn commands_go_to_the_window_they_are_about() {
        for (id, panel, wanted) in [
            ("close", false, Front),
            ("group.focusNext", false, Front),
            ("workbench.action.terminal.clear", false, Front),
            ("workbench.action.terminal.clear", true, Main),
            ("workbench.action.terminal.rename", false, Front),
            ("workbench.action.terminal.focusFind", false, Front),
            ("workbench.action.terminal.focusNext", false, Main),
            ("workbench.action.terminal.split", false, Front),
            ("workbench.action.terminal.newInNewWindow", false, Front),
            ("workbench.action.createTerminalEditorSide", false, Front),
            ("workbench.action.showAllEditors", false, Front),
            ("workbench.action.toggleFullScreen", false, Here),
            ("quickInput.accept", false, Here),
            ("workbench.action.closeWindow", false, Here),
            ("workbench.action.toggleCompactAuxiliaryWindow", false, Here),
            ("workbench.action.zoomIn", false, Quiet),
            ("commands", false, Here),
            ("list.focusDown", false, Here),
            ("imagePreview.zoomIn", false, Front),
            ("settings.action.search", false, Front),
            ("keybindings.editor.focusKeybindings", false, Front),
            ("save", false, Main),
        ] {
            assert_eq!(place(id, panel), wanted, "{id}");
        }
    }
}
