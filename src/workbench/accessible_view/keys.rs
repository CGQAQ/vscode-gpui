//! The keys of the view. All of them mean something else in an editor.
use super::*;
use gpui::OperatingSystem;

pub(crate) const CONTEXT: &str = "AccessibleView > Input";

pub(in crate::workbench) fn view_only(id: &str) -> bool {
    matches!(
        id,
        NEXT | PREVIOUS
            | SYMBOL
            | NEXT_CODE
            | PREVIOUS_CODE
            | LINK
            | NO_HINT
            | ACCEPT
            | MORE
            | LESS
            | GIVE_KEYS
            | CHANGE_KEYS
            | NEXT_COMMAND
            | PREVIOUS_COMMAND
            | BOTTOM
            | TOP
    )
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, VIEW | HELP | TERMINAL) || view_only(id)
}

/// The keys while the view has the keyboard.
pub(crate) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    let linux = os == OperatingSystem::Linux;
    [
        (NEXT, "alt-]"),
        (PREVIOUS, "alt-["),
        (SYMBOL, if mac { "cmd-shift-o" } else { "ctrl-shift-o" }),
        (SYMBOL, if mac { "cmd-shift-." } else { "ctrl-shift-." }),
        (NEXT_CODE, "cmd-alt-pagedown"),
        (PREVIOUS_CODE, "cmd-alt-pageup"),
        (LINK, "alt-h"),
        (NO_HINT, "alt-f6"),
        (ACCEPT, "ctrl-/"),
        (GIVE_KEYS, "alt-k"),
        (CHANGE_KEYS, "alt-a"),
        (NEXT_COMMAND, "alt-down"),
        (PREVIOUS_COMMAND, "alt-up"),
        (BOTTOM, if linux { "shift-end" } else { "cmd-end" }),
        (TOP, if linux { "shift-home" } else { "cmd-home" }),
    ]
    .into_iter()
}

#[derive(Debug, PartialEq)]
enum Press {
    Close,
    /// Open the address at the cursor.
    Follow,
}

/// What a key does that no command has. Typing ends the reading.
fn press(key: &Keystroke, typing: bool) -> Option<Press> {
    let held = key.modifiers;
    if held.control || held.alt || held.platform || held.function {
        return None;
    }
    match key.key.as_str() {
        "escape" if !held.shift => return Some(Press::Close),
        "enter" if !held.shift => return Some(Press::Follow),
        _ => {}
    }
    let typed = key.key_char.as_deref().unwrap_or(&key.key);
    let one = typed.chars().count() == 1 && !typed.contains(char::is_control);
    (typing && one).then_some(Press::Close)
}

/// The address in a line around a column.
fn address(line: &str, column: usize) -> Option<&str> {
    let starts = line.match_indices("http").map(|(at, _)| at);
    let found = starts.filter_map(|start| {
        let rest = &line[start..];
        if !rest.starts_with("https://") && !rest.starts_with("http://") {
            return None;
        }
        let len = rest.find(|c: char| c.is_whitespace() || "<>\"'`".contains(c));
        let whole = &rest[..len.unwrap_or(rest.len())];
        let mut address = whole.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        // A bracket at the end belongs to it if it was opened inside.
        while address.ends_with(')') && !address.contains('(') {
            address = &address[..address.len() - 1];
        }
        Some((start, address))
    });
    let mut found =
        found.filter(|(start, address)| (*start..=start + address.len()).contains(&column));
    found.next().map(|(_, address)| address)
}

impl Workbench {
    /// Keys that belong to the view before anything else gets them.
    pub(in crate::workbench) fn accessible_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(shown) = &self.accessible.shown else {
            return false;
        };
        if self.picker.is_some()
            || w.has_pending_keystrokes()
            || self.contributions.has_pending()
            || !shown.editor.focus_handle(cx).is_focused(w)
        {
            return false;
        }
        let typing = self.settings.get(CLOSE_ON_KEY, "") != false;
        match press(key, typing) {
            Some(Press::Close) => self.close_accessible(true, w, cx),
            Some(Press::Follow) => {
                let state = shown.editor.read(cx);
                let at = state.text().offset_to_point(state.cursor());
                let line = state.text().slice_line(at.row).to_string();
                if let Some(address) = address(&line, at.column) {
                    self.open_page(address, sites::From::Elsewhere, false, w, cx);
                }
            }
            None => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_escape_close_and_other_keys_stay() {
        fn press(key: &'static str, typing: bool) -> Option<Press> {
            super::press(&Keystroke::parse(key).unwrap(), typing)
        }
        assert_eq!(press("escape", false), Some(Press::Close));
        assert_eq!(press("enter", true), Some(Press::Follow));
        for key in ["a", "7", ".", "shift-b"] {
            assert_eq!(press(key, true), Some(Press::Close), "{key}");
            assert_eq!(press(key, false), None, "{key}");
        }
        for key in [
            "ctrl-a",
            "alt-k",
            "down",
            "pageup",
            "home",
            "f1",
            "tab",
            "shift-escape",
        ] {
            assert_eq!(press(key, true), None, "{key}");
        }
    }

    #[test]
    fn an_address_is_found_from_each_of_its_letters() {
        let line = "See docs (https://a.b/c_(d)), or http://e.f.";
        assert_eq!(address(line, 3), None);
        for column in [10, 20, 26] {
            assert_eq!(
                address(line, column),
                Some("https://a.b/c_(d))"),
                "{column}"
            );
        }
        assert_eq!(address(line, 40), Some("http://e.f"));
        assert_eq!(address("(https://a.b)", 4), Some("https://a.b"));
        assert_eq!(address("httpd runs", 2), None);
    }

    #[test]
    fn every_key_is_valid_and_belongs_to_a_command() {
        use OperatingSystem::{Linux, Mac, Windows};
        for os in [Mac, Windows, Linux] {
            for (id, key) in keys(os) {
                assert!(Keystroke::parse_with_os(key, os).is_ok(), "{key}");
                assert!(COMMANDS.iter().any(|entry| entry.0 == id), "{id}");
                assert!(view_only(id));
            }
        }
        let ours = COMMANDS.iter().filter(|entry| handles(entry.0));
        assert_eq!(ours.count(), 19);
    }
}
