//! Suggestions in terminals, as far as the workbench is needed: settings, the
//! commands of the list, and the extensions that suggest something in the shells
//! that someone opened.
use super::*;
use crate::{
    host::terminals::CompletionOptions,
    terminal::suggest::{Ask, Dress, Rules},
    workbench::view::cutout,
};

const SECTION: &str = "terminal.integrated.suggest";
const HELP: &str = "https://aka.ms/vscode-terminal-intellisense";

/// Commands that only mean something while the list is open. VS Code has none
/// of them in the command palette.
pub(in crate::workbench) const EXPLAIN: &str = "terminalSuggestToggleExplainMode";

pub(super) fn only_open(name: &str) -> bool {
    matches!(
        name,
        "selectPrevSuggestion"
            | "selectPrevPageSuggestion"
            | "selectNextSuggestion"
            | "selectNextPageSuggestion"
            | "acceptSelectedSuggestion"
            | "acceptSelectedSuggestionEnter"
            | "hideSuggestWidget"
            | "hideSuggestWidgetAndNavigateHistory"
            | "suggestToggleDetails"
            | "suggestToggleDetailsFocus"
            | EXPLAIN
            | "changeSelectionModeNever"
            | "changeSelectionModePartial"
            | "changeSelectionModeAlways"
            | "doNotShowSuggestOnType"
            | "showSuggestOnType"
            | "suggestLearnMore"
            | "configureSuggestSettings"
    )
}

/// The settings that a button below the list changes.
fn changes(name: &str) -> Vec<(&'static str, Value)> {
    let quick = |on: &str| json!({ "commands": on, "arguments": on, "unknown": "off" });
    match name {
        "changeSelectionModeNever" => vec![("selectionMode", json!("partial"))],
        "changeSelectionModePartial" => vec![("selectionMode", json!("always"))],
        "changeSelectionModeAlways" => vec![("selectionMode", json!("never"))],
        "doNotShowSuggestOnType" => vec![
            ("quickSuggestions", quick("off")),
            ("suggestOnTriggerCharacters", json!(false)),
        ],
        "showSuggestOnType" => vec![
            ("quickSuggestions", quick("on")),
            ("suggestOnTriggerCharacters", json!(true)),
        ],
        _ => vec![],
    }
}

impl Workbench {
    pub(super) fn configure_suggestions(&self, term: &Entity<Terminal>, cx: &mut Context<Self>) {
        let get = |key: &str| self.settings.whole(None, &format!("{SECTION}.{key}"), "");
        let rules = Rules::read(get);
        let kept = self.completion.stored.terminal();
        let (icons, covers) = (cx.weak_entity(), cx.weak_entity());
        let dress = Dress {
            icon: Box::new(move |name, folder, cx| {
                let app = icons.upgrade()?;
                let icons = &app.read(cx).file_icons;
                let path = PathBuf::from(name.trim_end_matches(['/', '\\']));
                if folder {
                    let icon = icons.folder(&path, false, false, cx);
                    return icon.map(gpui::IntoElement::into_any_element);
                }
                icons
                    .has_file(&path)
                    .then(|| icons.file(&path, document::language(&path), cx))
            }),
            cutout: Box::new(move || cutout(covers.clone())),
        };
        term.update(cx, |term, cx| {
            term.set_suggest_rules(rules, kept, cx);
            term.dress_suggestions(dress);
        });
    }

    /// Something changed that all lists share.
    fn share_suggestions(&mut self, cx: &mut Context<Self>) {
        for pane in self.terminals.panes.values() {
            self.configure_suggestions(&pane.terminal, cx);
        }
    }

    pub(super) fn suggest_wish(&mut self, ask: Ask, w: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Details(open) => self.store_suggestions(|stored| stored.details = open, cx),
            Ask::Size(size) => self.store_suggestions(|stored| stored.terminal_size = size, cx),
            Ask::Command(name) => {
                self.suggest_command_here(name, w, cx);
                return;
            }
        }
        self.share_suggestions(cx);
    }

    /// Commands for the list, by the last part of their names.
    pub(super) fn suggest_command_here(
        &mut self,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match name {
            "suggestLearnMore" => crate::external::open(HELP, cx),
            "configureSuggestSettings" => self.show_settings(Some(SECTION), w, cx),
            "resetSuggestWidgetSize" => self.suggest_wish(Ask::Size(None), w, cx),
            _ if !changes(name).is_empty() => {
                for (key, value) in changes(name) {
                    let key = format!("{SECTION}.{key}");
                    if let Err(error) = self.write_preference(false, &key, value, cx) {
                        let text = format!("Could not save the choice. {error:#}");
                        self.message("error", text, cx);
                        break;
                    }
                }
            }
            _ if only_open(name) => {
                if let Some(term) = self.focused_terminal(w, cx).cloned() {
                    term.update(cx, |term, cx| term.suggest_command(name, w, cx));
                }
            }
            _ => return false,
        }
        true
    }

    /// Ask the extensions for a private shell.
    pub(super) fn serve_shell(
        &self,
        id: Id,
        term: &Entity<Terminal>,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        cx.subscribe(term, move |this, term, event, cx| {
            let Id::Shell(number) = id else {
                return;
            };
            if this.is_local_shell(id) {
                return;
            }
            let Some(pane) = this.terminals.panes.get(&id).filter(|p| p.terminal == term) else {
                return;
            };
            let shell = term.read(cx);
            let message = match event {
                FromTerminal::Ready if !shell.is_far() => json!({
                    "type": "terminal", "op": "shellReady", "shell": shell.shell().name(),
                }),
                FromTerminal::Complete {
                    session,
                    command_line,
                    cursor_index,
                    explicit,
                } => json!({
                    "type": "terminal", "op": "completeShell", "id": number, "session": session,
                    "commandLine": command_line, "cursorIndex": cursor_index, "explicit": explicit,
                    "shell": shell.shell().name(), "name": pane.face.label.title,
                    "cwd": shell.current_folder(), "path": shell.path(),
                    "env": shell.variables(),
                }),
                FromTerminal::CancelCompletion { session } => {
                    json!({"type": "terminal", "op": "cancelShell", "session": session})
                }
                _ => return,
            };
            this.send(message);
        })
    }

    pub(super) fn forget_suggestions(&self, cx: &mut Context<Self>) {
        for (_, pane) in self.shells() {
            (pane.terminal).update(cx, |term, cx| term.set_completion_providers(None, cx));
        }
    }

    pub(super) fn shells(&self) -> impl Iterator<Item = (&Id, &Pane)> {
        let panes = self.terminals.panes.iter();
        panes.filter(|(id, _)| matches!(id, Id::Shell(_)))
    }

    /// All shells of the workbench ask extensions after the same characters.
    pub(super) fn share_triggers(&self, characters: Option<Vec<String>>, cx: &mut Context<Self>) {
        let options = characters.map(|triggers| CompletionOptions { triggers });
        // The extensions would look at the programs of this computer.
        let near = self
            .shells()
            .filter(|(id, pane)| !pane.terminal.read(cx).is_far() && !self.is_local_shell(**id));
        let near: Vec<&Pane> = near.map(|(_, pane)| pane).collect();
        for pane in near {
            let options = options.clone();
            (pane.terminal).update(cx, |term, cx| term.set_completion_providers(options, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_go_through_the_selection_modes() {
        let next = |name: &str| changes(name)[0].1.clone();
        assert_eq!(next("changeSelectionModeNever"), "partial");
        assert_eq!(next("changeSelectionModePartial"), "always");
        assert_eq!(next("changeSelectionModeAlways"), "never");
        assert!(changes("hideSuggestWidget").is_empty());
        for (key, value) in changes("showSuggestOnType") {
            let rules = Rules::read(|name| {
                if name == key {
                    value.clone()
                } else {
                    Value::Null
                }
            });
            assert_ne!(rules, Rules::read(|_| Value::Null), "{key}");
        }
    }

    #[test]
    fn every_command_of_the_list_exists() {
        let ids = COMMANDS.iter().map(|row| row.0);
        let names = ids.filter_map(|id| id.strip_prefix("workbench.action.terminal."));
        assert_eq!(names.filter(|name| only_open(name)).count(), 17);
        assert!(COMMANDS.iter().any(|row| row.0 == EXPLAIN));
    }
}
