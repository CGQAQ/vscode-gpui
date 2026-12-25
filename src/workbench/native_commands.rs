//! Built-in commands that extensions run by their VS Code names. The host
//! only forwards the IDs in its own list, and each one takes the same route
//! as a shortcut or the command palette, including any question it asks.
use super::*;

const CLOSE_EDITOR: &str = "workbench.action.closeActiveEditor";

pub(super) fn native(id: &str) -> Option<&'static str> {
    menus::native_id(id).or_else(|| COMMANDS.iter().find(|entry| entry.0 == id).map(|e| e.0))
}

/// Commands that fill in a search with what a shortcut names.
pub(super) fn takes_fields(id: &str) -> bool {
    search_editor::opens(id) || id == "workbench.action.findInFiles"
}

impl Workbench {
    pub(super) fn native_command(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.undo_with_focus(id, w, cx) {
            return true;
        }
        if self.editor_command(id, arg, true, w, cx) {
            return true;
        }
        // Without an editor, only the shortcut closes the window.
        if id == CLOSE_EDITOR && self.tabs.is_empty() && !self.groups.split() {
            return true;
        }
        if !arg.is_null() {
            // Without an argument it goes on as any other command.
            self.guide_event(&format!("onCommand:{id}"), cx);
        }
        match id {
            walkthroughs::OPEN if !arg.is_null() => {
                self.guide_command_with(id, arg, w, cx);
                return true;
            }
            id if walkthroughs::takes_step(id) => {
                self.guide_command_with(id, arg, w, cx);
                return true;
            }
            "undo" | "redo" => {
                let found = self
                    .tabs
                    .get(self.active)
                    .is_some_and(|t| t.binary().is_some());
                self.binary_action(self.active, id, false);
                return found;
            }
            "workbench.action.findInFiles" if arg.is_object() => {
                self.find_in_files(arg, w, cx);
                return true;
            }
            "workbench.action.openSettings" => {
                self.open_settings(arg, w, cx);
                return true;
            }
            menus::shortcuts::OPEN if arg.is_string() => {
                self.search_shortcuts(arg.as_str().unwrap(), w, cx);
                return true;
            }
            settings::files::PAGE => {
                let query = arg.as_str().or_else(|| arg["query"].as_str());
                self.show_settings(query, w, cx);
                return true;
            }
            "workbench.action.openSettingsJson" | "workbench.action.openWorkspaceSettingsFile"
                if settings::files::wanted(arg).is_some() =>
            {
                self.command(&Cmd(menus::native_id(id).unwrap()), w, cx);
                self.reveal_wanted(arg, w, cx);
                return true;
            }
            id if self.run_terminal_command(id, arg, w, cx) => return true,
            id if settings::commands::handles(id) => {
                self.settings_command(id, arg, w, cx);
                return true;
            }
            id if search_editor::opens(id) => {
                self.open_search_with(id, arg, w, cx);
                return true;
            }
            new_file::CREATE => {
                self.create_new_file(arg, w, cx);
                return true;
            }
            editor_types::WITH if arg.is_string() => {
                let id = arg.as_str().unwrap();
                if self.compares_editors() {
                    self.reopen_compared(id, w, cx);
                } else {
                    self.reopen_as(id);
                }
                return true;
            }
            projects::from_editor::OPEN if arg.is_object() => {
                self.open_edited_workspace(file_commands::named(arg), w, cx);
                return true;
            }
            id if file_commands::handles(id) => {
                let path = file_commands::named(arg);
                if path.is_none() && arg["scheme"].is_string() {
                    return false;
                }
                self.file_command(id, path, w, cx);
                return true;
            }
            id if lookalikes::handles(id) => {
                self.lookalike_command(id, arg, w, cx);
                return true;
            }
            id if notebook::handles(id) && arg.is_object() => {
                return self.cell_call(id, arg, w, cx);
            }
            id if self.log_command_with(id, arg, w, cx) => return true,
            // Some of them are also in the palette, under their own names.
            id if native(id).is_none() && self.place_command(id, arg, w, cx) => return true,
            id if inline::snooze::handles(id) => {
                self.inline_command(id, arg, w, cx);
                return true;
            }
            id if editor_walk::handles(id) => {
                self.walk_editors(id, arg, w, cx);
                return true;
            }
            id if developer::report::handles(id) => {
                self.open_report(id, arg, w, cx);
                return true;
            }
            id if updates::handles(id) => {
                self.call_update_command(id, arg, w, cx);
                return true;
            }
            debug::INSTALL_DEBUGGERS if arg.is_string() => {
                self.find_debuggers(arg.as_str(), w, cx);
                return true;
            }
            id if gallery::commands::takes_argument(id) => {
                return self.gallery_request(id, arg, w, cx);
            }
            _ => {}
        }
        let Some(id) = native(id) else {
            return false;
        };
        self.command(&Cmd(id), w, cx);
        true
    }

    /// Open the settings that match a text.
    pub(super) fn show_settings(
        &mut self,
        query: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_preferences(w, cx);
        if let Some(query) = query
            && let Some(Tab::Settings(page)) = self.tabs.get(self.active)
        {
            let query = query.to_owned();
            page.filter
                .clone()
                .update(cx, |input, cx| input.set_value(query, w, cx));
        }
    }

    /// Extensions fill in the search fields. Fields they leave out stay as
    /// the user had them, except the search text itself.
    pub(super) fn find_in_files(&mut self, arg: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let place = self.text_place(cx);
        let mut fields = vec![];
        for (key, input) in [
            ("query", self.search.query.clone()),
            ("replace", self.search.replacement.clone()),
            ("filesToInclude", self.search.include.clone()),
            ("filesToExclude", self.search.exclude.clone()),
        ] {
            let Some(value) = arg[key].as_str() else {
                continue;
            };
            match place.resolve(value, key.starts_with("files")) {
                Ok(value) => fields.push((input, value)),
                Err(why) => return self.message("error", why, cx),
            }
        }
        for (input, value) in fields {
            input.update(cx, |input, cx| input.set_value(value, w, cx));
        }
        let search = &mut self.search;
        for (key, option) in [
            ("isRegex", &mut search.regex),
            ("isCaseSensitive", &mut search.case),
            ("matchWholeWord", &mut search.word),
            ("preserveCase", &mut search.preserve_case),
            ("onlyOpenEditors", &mut search.only_open),
            ("showIncludesExcludes", &mut search.filters),
        ] {
            if let Some(value) = arg[key].as_bool() {
                *option = value;
            }
        }
        if arg["query"].is_string() {
            search.escaped = false;
        }
        if arg["replace"].is_string() {
            search.replacing = true;
        }
        if arg["filesToInclude"].is_string() || arg["filesToExclude"].is_string() {
            search.filters = true;
        }
        if let Some(value) = arg["useExcludeSettingsAndIgnoreFiles"].as_bool() {
            search.ignore_excludes = !value;
        }
        self.show_side(Sidebar::Search, w, cx);
        if arg["triggerSearch"] != false {
            self.run_search(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_the_host_forwards_has_a_native_action() {
        let source = include_str!("../../host/src/native-commands.mjs");
        let list = source
            .split_once("new Set([")
            .and_then(|(_, rest)| rest.split_once("]);"))
            .unwrap()
            .0;
        let ids = list.split('\'').skip(1).step_by(2).collect::<Vec<_>>();
        assert!(ids.len() > 60);
        for id in &ids {
            if *id == editor_walk::AT {
                // This one names its tab with an argument.
                assert!(editor_walk::handles(id));
                continue;
            }
            if *id == code_actions::ANY {
                // This one names a kind of action with an argument.
                assert!(code_actions::handles(id));
                continue;
            }
            if gallery::commands::takes_argument(id)
                || developer::report::handles(id)
                || walkthroughs::takes_step(id)
            {
                continue;
            }
            if file_commands::handles(id) {
                // These can name a file.
                assert!(COMMANDS.iter().any(|entry| entry.0 == *id), "{id}");
                continue;
            }
            let native = native(id).unwrap_or_else(|| panic!("{id}"));
            assert!(COMMANDS.iter().any(|entry| entry.0 == native), "{id}");
        }
        // Approvals, ports, changes of profiles and quitting stay in the user's hands.
        for id in ids {
            // Leaving the text of a cell is not quitting the app.
            let id = id.replace("quitEdit", "");
            // This one only searches in the settings.
            let id = id.replace("filterUntrusted", "");
            // These two only show a list in the Extensions view.
            if ["Unsupported", "PartiallySupported"].iter().any(|kind| {
                id == format!("workbench.views.extensions.untrusted{kind}Extensions.focus")
            }) {
                continue;
            }
            assert!(!id.contains("trust") && !id.contains("quit") && !id.contains("Port"));
            assert!(!id.starts_with("codeGPUI."));
        }
    }
}
