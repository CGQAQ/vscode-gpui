//! The commands that work on an open list, and their keys.
use super::*;
use gpui::OperatingSystem;

/// What the keys do while a list is open.
pub(in crate::workbench) fn keys(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    let pick = move |on_mac, other| if mac { on_mac } else { other };
    let more = [
        ("quickInput.next", "ctrl-n"),
        ("quickInput.previous", "ctrl-p"),
    ];
    [
        ("quickInput.next", "down"),
        ("quickInput.previous", "up"),
        ("quickInput.pageNext", "pagedown"),
        ("quickInput.pagePrevious", "pageup"),
        ("quickInput.first", "ctrl-home"),
        ("quickInput.last", "ctrl-end"),
        (NEXT_GROUP, pick("cmd-down", "alt-down")),
        (PREVIOUS_GROUP, pick("cmd-up", "alt-up")),
        (
            "quickInput.nextSeparator",
            pick("cmd-alt-down", "ctrl-alt-down"),
        ),
        (
            "quickInput.previousSeparator",
            pick("cmd-alt-up", "ctrl-alt-up"),
        ),
        ("quickInput.accept", "enter"),
        ("quickInput.acceptInBackground", "right"),
        ("quickInput.hide", "escape"),
        ("quickInput.toggleCheckbox", "space"),
        (HOVER, "ctrl-space"),
        (BACK, back_key(os)),
    ]
    .into_iter()
    .chain(more.into_iter().filter(move |_| mac))
}

/// The same with all keys that can be down as well.
#[cfg(test)]
pub(in crate::workbench) fn held(os: OperatingSystem) -> Vec<(&'static str, String)> {
    let mac = os == OperatingSystem::Mac;
    let names = [
        "down", "up", "pagedown", "pageup", "home", "end", "enter", "right", "escape",
    ];
    let mut all = vec![];
    for name in names {
        for bits in 1..16 {
            let held = ["ctrl-", "alt-", "shift-", "cmd-"].iter().enumerate();
            let held = held.filter(|(bit, _)| bits & 1 << bit != 0);
            if bits & 8 != 0 && !mac {
                continue;
            }
            let keys: String = held.map(|(_, key)| *key).chain([name]).collect();
            let key = Keystroke::parse_with_os(&keys, os).unwrap();
            if let Some(id) = command(&key, os) {
                all.push((id, keys));
            }
        }
    }
    all
}

/// Tells more about the chosen row, or stops to.
pub(in crate::workbench) const HOVER: &str = "quickInput.toggleHover";

const PREVIEW_NAME: &str = "acceptRenameInputWithPreview";
const NEXT_NAME: &str = "focusNextRenameSuggestion";
const PREVIOUS_NAME: &str = "focusPreviousRenameSuggestion";

const BACK: &str = "workbench.action.quickInputBack";

fn back_key(os: OperatingSystem) -> &'static str {
    match os {
        OperatingSystem::Mac => "ctrl--",
        OperatingSystem::Windows => "alt-left",
        _ => "ctrl-alt--",
    }
}

/// In a list that is held open by a modifier key these go to the next row.
const NEXT_GROUP: &str = "quickInput.nextSeparatorWithQuickAccessFallback";
const PREVIOUS_GROUP: &str = "quickInput.previousSeparatorWithQuickAccessFallback";

/// The command of a key. Several modifiers may be down as well, because the
/// list may be open for as long as one of them is.
fn command(key: &Keystroke, os: OperatingSystem) -> Option<&'static str> {
    if menus::is_key(key, back_key(os), os) {
        return Some(BACK);
    }
    let mac = os == OperatingSystem::Mac;
    let held = key.modifiers;
    if held.shift && key.key != "enter" {
        return None;
    }
    let is_control = held == gpui::Modifiers::control();
    let group = if mac { held.platform } else { held.alt };
    let both = if mac {
        held.platform && (held.alt || held.control)
    } else {
        held.alt && held.control
    };
    let step = |both_ways: [&'static str; 3]| match (both, group) {
        (true, _) => both_ways[2],
        (_, true) => both_ways[1],
        _ => both_ways[0],
    };
    Some(match key.key.as_str() {
        "n" if mac && is_control => "quickInput.next",
        "p" if mac && is_control => "quickInput.previous",
        "escape" if held.modified() => "quickInput.hide",
        "down" => step(["quickInput.next", NEXT_GROUP, "quickInput.nextSeparator"]),
        "up" => step([
            "quickInput.previous",
            PREVIOUS_GROUP,
            "quickInput.previousSeparator",
        ]),
        "pagedown" => "quickInput.pageNext",
        "pageup" => "quickInput.pagePrevious",
        "home" if held.control => "quickInput.first",
        "end" if held.control => "quickInput.last",
        "enter" => "quickInput.accept",
        "right" => "quickInput.acceptInBackground",
        "space" if held.control && !held.alt && !held.platform => HOVER,
        _ => return None,
    })
}

const PAGE: usize = 11;

/// Every list has its own two commands, all of which do the same.
pub(super) const NAVIGATE: &str = "workbench.action.quickOpenNavigate";
pub(super) const RECENT: &str = "workbench.action.quickOpenRecent";
pub(in crate::workbench) const TOP: &str = "workbench.action.alignQuickInputTop";
pub(in crate::workbench) const CENTER: &str = "workbench.action.alignQuickInputCenter";

/// Commands that mean nothing without an open list.
pub(in crate::workbench) fn list_only(id: &str) -> bool {
    let Some(name) = id.strip_prefix("workbench.action.") else {
        return id.starts_with("quickInput.")
            || matches!(id, PREVIEW_NAME | NEXT_NAME | PREVIOUS_NAME);
    };
    id.starts_with(NAVIGATE)
        || matches!(
            name,
            "quickOpenSelectNext"
                | "quickOpenSelectPrevious"
                | "focusQuickOpen"
                | "acceptSelectedQuickOpenItem"
                | "alternativeAcceptSelectedQuickOpenItem"
                | "closeQuickOpen"
                | "quickPickManyToggle"
                | "quickInputBack"
        )
}

/// What key bindings can ask about the open list.
#[derive(Default)]
pub(in crate::workbench) struct Context {
    open: bool,
    list: bool,
    at_end: bool,
    mode: Option<Mode>,
    recent: bool,
    centered: bool,
}

impl Context {
    pub fn open(&self) -> bool {
        self.open
    }

    pub fn get(&self, key: &str) -> Option<&'static str> {
        let mode = |mode| self.mode == Some(mode);
        let yes = match key {
            "inQuickOpen" | "inQuickInput" => self.open,
            "quickInputType" => {
                return Some(match (self.open, self.list) {
                    (false, _) => "",
                    (_, true) => "quickPick",
                    (_, false) => "inputBox",
                });
            }
            "quickInputAlignment" => {
                return Some(if self.centered { "center" } else { "top" });
            }
            "cursorAtEndOfQuickInputBox" => self.at_end,
            "inRecentFilesPicker" => self.recent,
            "inFilesPicker" => mode(Mode::Files),
            "inCommandsPicker" => mode(Mode::Commands),
            "inFileSymbolsPicker" => mode(Mode::Symbols),
            "inWorkspaceSymbolsPicker" => mode(Mode::AllSymbols),
            "inTextSearchPicker" => mode(Mode::Text),
            "inEditorsPicker" => mode(Mode::Editors),
            "inViewsPicker" => mode(Mode::Views),
            "inTerminalPicker" | "inTerminalsPicker" => mode(Mode::Terminals),
            "inTasksPicker" => mode(Mode::Tasks),
            "inLaunchConfigurationsPicker" => mode(Mode::Debug),
            _ => return None,
        };
        Some(if yes { "true" } else { "false" })
    }
}

impl Workbench {
    pub(in crate::workbench) fn quick_context(&self, cx: &App) -> Context {
        let Some(picker) = &self.picker else {
            return Context {
                centered: self.quick.stored.centered,
                ..Default::default()
            };
        };
        let text_only = picker.input().is_some() && self.choices.is_empty();
        Context {
            open: true,
            list: !text_only,
            at_end: self.at_text_end(cx),
            mode: self.quick_mode(),
            recent: matches!(picker, Picker::Recent),
            centered: self.quick.stored.centered,
        }
    }

    fn at_text_end(&self, cx: &App) -> bool {
        let query = self.query.read(cx);
        let end = query.value().len();
        query.selected_range() == (end..end)
    }

    /// What an open list does with a key, for the tools that explain keys.
    pub(in crate::workbench) fn key_in_list(
        &self,
        key: &Keystroke,
        cx: &App,
    ) -> Option<&'static str> {
        self.picker.as_ref()?;
        if key.key == "escape" && !key.modifiers.modified() {
            return Some("quickInput.hide");
        }
        command(key, cx.platform_info().os).filter(|id| {
            *id != "quickInput.acceptInBackground" || self.at_text_end(cx) && self.stays_open()
        })
    }

    /// Keys that lists know. The others follow later.
    pub(in crate::workbench) fn quick_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let Some(id) = command(key, cx.platform_info().os) else {
            return false;
        };
        if self.takes_key(id, key, w, cx) {
            return false;
        }
        let held = key.modifiers;
        // Typed text and other lists still need this key.
        if id == "quickInput.acceptInBackground" && !(self.at_text_end(cx) && self.stays_open()) {
            return false;
        }
        let how = How {
            background: id == "quickInput.acceptInBackground",
            ..How::pressed(held, cx)
        };
        self.list_command(id, how, w, cx)
    }

    /// Lists from which several things can be opened one after the other.
    fn stays_open(&self) -> bool {
        matches!(self.quick_mode(), Some(Mode::Files | Mode::Text))
            || matches!(&self.picker, Some(Picker::LocalHistory(menu)) if menu.stays_open())
    }

    pub(super) fn list_command(
        &mut self,
        id: &str,
        how: How,
        w: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let last = self.choices.len().saturating_sub(1);
        let held = self.quick.held;
        match id {
            "quickInput.next" => self.move_choice(false, cx),
            "quickInput.previous" => self.move_choice(true, cx),
            NEXT_GROUP if held => self.move_choice(false, cx),
            PREVIOUS_GROUP if held => self.move_choice(true, cx),
            NEXT_GROUP | "quickInput.nextSeparator" => self.move_group(false, cx),
            PREVIOUS_GROUP | "quickInput.previousSeparator" => self.move_group(true, cx),
            "quickInput.pageNext" => {
                self.select_near((self.selected + PAGE).min(last), false, cx);
            }
            "quickInput.pagePrevious" => {
                self.select_near(self.selected.saturating_sub(PAGE), true, cx);
            }
            "quickInput.first" => self.select_near(0, false, cx),
            "quickInput.last" => self.select_near(last, true, cx),
            "quickInput.accept" => self.choose_with(self.selected, how, w, cx),
            NEXT_NAME | PREVIOUS_NAME => {
                let input = self.picker.as_ref().and_then(Picker::input);
                if input.is_none_or(|input| input.options.rename_session.is_none()) {
                    return false;
                }
                self.move_choice(id == PREVIOUS_NAME, cx);
            }
            PREVIEW_NAME => {
                let input = self.picker.as_ref().and_then(Picker::input);
                if !input.is_some_and(|input| input.options.preview) {
                    return false;
                }
                let how = How {
                    preview: true,
                    ..how
                };
                self.choose_with(self.selected, how, w, cx);
            }
            "quickInput.acceptInBackground" => {
                if self.stays_open() {
                    self.choose_with(self.selected, how, w, cx);
                }
            }
            "quickInput.hide" => self.leave_quick(w, cx),
            HOVER => {
                self.quick.card = !self.quick.card && !self.choices.is_empty();
                cx.notify();
            }
            BACK => self.press_back(),
            "quickInput.toggleCheckbox" => {
                self.toggle_choice(self.selected, w, cx);
            }
            _ => return false,
        }
        if !matches!(id, "quickInput.accept" | "quickInput.hide" | BACK) {
            self.path_moved(w, cx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_choose_between_rows_and_groups() {
        for (os, keys, id) in [
            (OperatingSystem::Windows, "down", "quickInput.next"),
            (OperatingSystem::Windows, "ctrl-down", "quickInput.next"),
            (OperatingSystem::Windows, "alt-down", NEXT_GROUP),
            (
                OperatingSystem::Linux,
                "ctrl-alt-up",
                "quickInput.previousSeparator",
            ),
            (OperatingSystem::Mac, "ctrl-up", "quickInput.previous"),
            (OperatingSystem::Mac, "cmd-up", PREVIOUS_GROUP),
            (
                OperatingSystem::Mac,
                "cmd-ctrl-down",
                "quickInput.nextSeparator",
            ),
            (
                OperatingSystem::Windows,
                "ctrl-pagedown",
                "quickInput.pageNext",
            ),
            (OperatingSystem::Windows, "ctrl-home", "quickInput.first"),
            (OperatingSystem::Windows, "ctrl-space", HOVER),
            (OperatingSystem::Mac, "ctrl-space", HOVER),
            (OperatingSystem::Windows, "shift-enter", "quickInput.accept"),
            (
                OperatingSystem::Windows,
                "alt-right",
                "quickInput.acceptInBackground",
            ),
            (OperatingSystem::Windows, "alt-left", BACK),
            (OperatingSystem::Linux, "ctrl-alt--", BACK),
        ] {
            let key = Keystroke::parse_with_os(keys, os).unwrap();
            assert_eq!(command(&key, os), Some(id), "{keys}");
        }
        for keys in ["home", "shift-down", "shift-right", "a", "space"] {
            assert_eq!(
                command(&Keystroke::parse(keys).unwrap(), OperatingSystem::Windows),
                None
            );
        }
    }

    #[test]
    fn every_key_is_the_one_of_its_command() {
        for os in [OperatingSystem::Mac, OperatingSystem::Windows] {
            for (id, keys) in keys(os) {
                assert!(list_only(id));
                let key = Keystroke::parse_with_os(keys, os).unwrap();
                let found = command(&key, os);
                // Escape and Space have more than one meaning.
                assert!(
                    found == Some(id) || matches!(keys, "escape" | "space"),
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn conditions_tell_the_lists_apart() {
        let files = Context {
            open: true,
            list: true,
            at_end: false,
            mode: Some(Mode::Files),
            ..Default::default()
        };
        assert_eq!(files.get("inFilesPicker"), Some("true"));
        assert_eq!(files.get("inCommandsPicker"), Some("false"));
        assert_eq!(files.get("quickInputType"), Some("quickPick"));
        assert_eq!(files.get("editorFocus"), None);
        assert_eq!(Context::default().get("inQuickOpen"), Some("false"));
        assert_eq!(Context::default().get("quickInputType"), Some(""));
    }
}
