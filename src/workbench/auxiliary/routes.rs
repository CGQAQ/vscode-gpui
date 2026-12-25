//! Which window a command works in. The main window has the views, the
//! notifications and the bars. Everything about an editor belongs to the
//! window that shows the active one.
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

/// Commands of the category View that are about editors.
fn about_editors(id: &str) -> bool {
    matches!(
        id,
        "close"
            | "next"
            | "previous"
            | "reopenClosed"
            | "openWith"
            | "split"
            | "split.down"
            | "wrap"
            | reload::REVERT_CLOSE
            | scroll_lock::TOGGLE
            | scroll_lock::HOLD
            | view::tab_strip::KEEP
    ) || id.starts_with("group.")
        || id.starts_with("editor.")
        || id.starts_with("notebook.")
        || id.starts_with("workbench.action.splitEditor")
        || linked::is_split(id)
        || closing::handles(id)
        || crumbs::handles(id)
        || editor_switch::handles(id)
        || editor_types::handles(id)
        || editor_walk::handles(id)
        || group_navigation::handles(id)
        || group_sizing::handles(id)
        || group_merge::handles(id)
        || halves::handles(id)
        || modal::handles(id)
        || tab_moves::handles(id)
        || auxiliary::handles(id)
}

/// Commands that show or use something of the main window, although their
/// titles don't tell.
fn about_main(id: &str) -> bool {
    notices::handles(id)
        || accounts::handles(id)
        || updates::handles(id)
        || id.starts_with("views.moveView")
        || matches!(
            id,
            "workbench.actions.menubar.focus"
                | "refresh"
                | "terminalProfile"
                | file_commands::SHOW
                | file_commands::SHOW_ACTIVE
                | file_commands::FOCUS
                | file_commands::SHELL
                | open_editors::FOCUS
                | windows::CLOSE_FOLDER
                | windows::QUIT
        )
}

/// The place of a command by the category in its title.
fn place_of(category: Option<&str>) -> Place {
    match category {
        // What they show finds the main window by itself.
        Some("Debug" | "Test" | "Test Coverage") => Place::Quiet,
        Some(
            "Banner" | "Breakpoints" | "Call Stack" | "Code GPUI" | "Debug Console" | "Developer"
            | "Explorer" | "Extensions" | "Help" | "Issue Reporter" | "Loaded Scripts"
            | "Notifications" | "Outline" | "Output" | "Ports" | "Problems" | "Refactor Preview"
            | "Run and Debug" | "Search" | "Source Control" | "Status Bar" | "Tasks"
            | "Test Results" | "Timeline" | "Variables" | "View" | "Watch" | "Welcome"
            | "Workspaces",
        ) => Place::Main,
        _ => Place::Front,
    }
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
        || parts::about_window(id)
        || Workbench::opens_quick(id)
        || window_focus::handles(id);
    if here {
        return Place::Here;
    }
    let quiet = id == "autoSave"
        || frame::handles(id)
        || matches!(
            id,
            terminals::ZOOM_IN | terminals::ZOOM_OUT | terminals::ZOOM_RESET
        );
    if quiet {
        return Place::Quiet;
    }
    if about_page(id) || about_editors(id) {
        return Place::Front;
    }
    if about_main(id) {
        return Place::Main;
    }
    let title = COMMANDS.iter().find(|(known, ..)| *known == id);
    // Keys that only mean something to what has the keyboard have no title.
    title.map_or(Place::Here, |(_, title, _)| {
        place_of(title.split_once(": ").map(|(category, _)| category))
    })
}

/// Whether a command only does something in the main window.
pub(super) fn about_main_window(id: &str) -> bool {
    matches!(place(id, false), Place::Main | Place::Quiet)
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
            // A question needs an answer.
            let asks = app.picker.is_some() && app.auxiliary.asked == MAIN;
            if place == Place::Quiet && asks && !services::smoke_test() {
                crate::workbench::front::bring(w, cx);
            }
        });
        true
    }

    /// Commands about the frame of another window. False for those that work
    /// the same way in every window.
    fn frame_of(&mut self, id: u64, cmd: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        match cmd {
            windows::CLOSE => self.leave_window(id, false, w, cx),
            frame::FULL_SCREEN => w.toggle_fullscreen(),
            // Unlike `raise`, this moves the keyboard in the checks as well, but
            // only between windows of the app.
            window_focus::MAIN => self.run_in(MAIN, false, cx, |app, w, cx| {
                crate::workbench::front::bring(w, cx);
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
            ("save", false, Front),
            ("editor.action.commentLine", false, Front),
            ("editor.fold", false, Front),
            ("format", false, Front),
            ("back", false, Front),
            ("git.commit", false, Front),
            ("theme", false, Front),
            ("explorer", false, Main),
            ("scm", false, Main),
            ("revealInExplorer", false, Main),
            ("workbench.action.focusSideBar", false, Main),
            ("workbench.action.toggleZenMode", false, Main),
            ("notifications.showList", false, Main),
            ("workbench.action.tasks.runTask", false, Here),
            ("runTask", false, Main),
            ("debug.start", false, Quiet),
        ] {
            assert_eq!(place(id, panel), wanted, "{id}");
        }
    }
}
