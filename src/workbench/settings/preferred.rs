//! Which ways to drop files and to paste come first. They have no list of
//! their own, so the commands go to the settings in the file.
use super::*;
use crate::jsonc::member;
use gpui::EntityInputHandler as _;
use gpui_kit::component::RopeExt as _;

pub(in crate::workbench) const DROP_ACTION: &str = "workbench.action.configurePreferredDropAction";
pub(in crate::workbench) const PASTE_ACTION: &str =
    "workbench.action.configurePreferredPasteAction";
pub(in crate::workbench) const DROP: &str = "editor.dropIntoEditor.preferences";
pub(in crate::workbench) const PASTE: &str = "editor.pasteAs.preferences";

/// The end of the list with this name, where the next entry goes.
fn place(raw: &str, key: &str) -> Option<usize> {
    let mark = raw.len() - raw.trim_start_matches('\u{feff}').len();
    let plain = stripped(&raw[mark..]).ok()?;
    let value = member(&plain, key).ok()??;
    let list = plain[value.clone()].strip_suffix(b"]")?;
    Some(mark + value.start + list.trim_ascii_end().len())
}

/// What is new in a text, and where that starts.
fn added<'a>(old: &str, new: &'a str) -> (usize, &'a str) {
    let same = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b);
    let mut start = same.count();
    while !new.is_char_boundary(start) {
        start -= 1;
    }
    (
        start,
        &new[start..start + new.len().saturating_sub(old.len())],
    )
}

impl Workbench {
    pub(in crate::workbench) fn configure_preferred(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = if id == DROP_ACTION { DROP } else { PASTE };
        if let Err(e) = self.write_in_file(key, w, cx) {
            self.message("error", format!("Could not open preferences. {e:#}"), cx);
        }
    }

    /// Show a list in the settings file. A new one is there to be saved.
    fn write_in_file(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let path = self.user_file(key)?;
        self.open_or_create(&path, w, cx)?;
        let editor = self.tabs.get(self.active).and_then(Tab::editor).cloned();
        let editor = editor.context("The file did not open.")?;
        let old = editor.read(cx).text().to_string();
        if place(&old, key).is_none() {
            let new = storage::change(&old, &[key], Some(&json!([])))?;
            let (at, text) = added(&old, &new);
            ensure!(
                format!("{}{text}{}", &old[..at], &old[at..]) == new,
                "Set {key} in the file."
            );
            editor.update(cx, |state, cx| {
                let at = state.text().offset_to_offset_utf16(at);
                state.replace_text_in_range(Some(at..at), text, w, cx);
            });
        }
        let text = editor.read(cx).text().clone();
        if let Some(at) = place(&text.to_string(), key) {
            self.open_file(&path, Some(Pos::at(&text, at)), w, cx);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_goes_to_the_end_of_the_list() {
        let at = |raw: &str| place(raw, "a").map(|at| raw[..at].to_owned());
        assert_eq!(at(r#"{"a": []}"#).as_deref(), Some(r#"{"a": ["#));
        let raw = "\u{feff}{\n  // é\n  \"a\": [\n    \"x\", // y\n  ],\n}";
        let found = at(raw).unwrap();
        assert!(found.ends_with("\"x\""), "{found}");
        assert_eq!(at(r#"{"a": 1}"#), None);
        assert_eq!(at(r#"{"b": []}"#), None);
        assert_eq!(at("{"), None);
    }

    #[test]
    fn a_new_list_is_one_piece_of_text() -> Result<()> {
        for old in [
            "",
            "{\n}\n",
            "{\n  \"b\": 1\n}\n",
            "{\r\n  \"b\": \"ü\", // c\r\n}\r\n",
        ] {
            let new = storage::change(old, &["a"], Some(&json!([])))?;
            let (at, text) = added(old, &new);
            assert_eq!(format!("{}{text}{}", &old[..at], &old[at..]), new);
            assert!(place(&new, "a").is_some(), "{new}");
        }
        Ok(())
    }
}
