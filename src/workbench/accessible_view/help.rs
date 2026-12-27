//! The help with the keys that the user has.
use super::*;
use crate::workbench::menus::{key_label, user::canonical};
use std::collections::HashMap;

pub(super) struct Help {
    pub text: String,
    pub commands: [Vec<String>; 2],
}

/// Remember a command in one of the two lists.
pub(super) fn note(lists: &mut [Vec<String>; 2], name: &str, has_key: bool) {
    let list = &mut lists[usize::from(!has_key)];
    let id = canonical(name);
    if !list.iter().any(|known| known == id) {
        list.push(id.to_owned());
    }
}

/// Put the keys in. The commands come back in two lists: those with a key and
/// those without.
fn fill(guide: &str, key: &dyn Fn(&str) -> Option<String>) -> (String, [Vec<String>; 2]) {
    let mut out = String::new();
    let mut commands: [Vec<String>; 2] = Default::default();
    let mut rest = guide;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, after)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        rest = after;
        let label = key(name);
        out.push_str(label.as_deref().unwrap_or("has no key"));
        if !name.starts_with("key:") {
            note(&mut commands, name, label.is_some());
        }
    }
    out.push_str(rest);
    (out, commands)
}

impl Workbench {
    /// The label of a key such as `cmd-enter`.
    fn written_key(&self, key: &str, cx: &App) -> Option<String> {
        let os = cx.platform_info().os;
        let key = match os {
            gpui::OperatingSystem::Mac => key.to_owned(),
            _ => key.replace("cmd-", "ctrl-"),
        };
        let stroke = Keystroke::parse_with_os(&key, os).ok()?;
        let stroke = gpui::KeybindingKeystroke::from_keystroke(stroke);
        Some(key_label(&[stroke], os))
    }

    /// The key of a command, for a text.
    pub(super) fn key_of(
        &self,
        keys: &HashMap<String, String>,
        id: &str,
        cx: &App,
    ) -> Option<String> {
        match id.strip_prefix("key:") {
            Some(key) => self.written_key(key, cx),
            None => keys.get(canonical(id)).cloned(),
        }
    }

    pub(super) fn help_text(&self, topic: Topic, setting: Option<&str>, cx: &App) -> Help {
        let keys = self.key_names(cx.platform_info().os);
        let key = |id: &str| self.key_of(&keys, id, cx);
        let (text, commands) = fill(guides::guide(topic), &key);
        let hints = setting.is_some_and(|key| self.verbose(key));
        self.with_end(Help { text, commands }, hints, topic.link().is_some(), &key)
    }

    /// Say at the end what there is to do with the help itself.
    pub(super) fn with_end(
        &self,
        help: Help,
        hints: bool,
        link: bool,
        key: &dyn Fn(&str) -> Option<String>,
    ) -> Help {
        let Help { mut text, commands } = help;
        text.push_str("\n\n## This help\n");
        let mut more = |guide| {
            text.push_str("\n- ");
            text.push_str(&fill(guide, key).0);
        };
        more("Close it: {key:escape}");
        more(match self.reader_optimized() {
            true => {
                "The window serves a screen reader. To end that: {editor.action.toggleScreenReaderAccessibilityMode}"
            }
            false => {
                "The window doesn't serve a screen reader now. To change that: {editor.action.toggleScreenReaderAccessibilityMode}"
            }
        });
        if hints {
            more(
                "No more hints that there is a help here: {editor.action.accessibleViewDisableHint}",
            );
        }
        if link {
            more("Open a page with more about it: {editor.action.accessibilityHelpOpenHelpLink}");
        }
        if !commands[1].is_empty() {
            more(
                "Give keys to the commands that have none: {editor.action.accessibilityHelpConfigureKeybindings}",
            );
        }
        if !commands[0].is_empty() {
            more(
                "Change the keys of the others: {editor.action.accessibilityHelpConfigureAssignedKeybindings}",
            );
        }
        Help { text, commands }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOPICS: [Topic; 21] = [
        Topic::Editor,
        Topic::Diff,
        Topic::Merge,
        Topic::Notebook,
        Topic::Repl,
        Topic::Terminal,
        Topic::Console,
        Topic::Debug,
        Topic::Comments,
        Topic::Changes,
        Topic::Files,
        Topic::Search,
        Topic::Find,
        Topic::TerminalFind,
        Topic::PageFind,
        Topic::ProblemFilter,
        Topic::OutputFilter,
        Topic::Shortcuts,
        Topic::Walkthrough,
        Topic::Notes,
        Topic::View,
    ];

    #[test]
    fn keys_replace_the_names_of_commands() {
        let key = |id: &str| (id != "b").then(|| format!("<{id}>"));
        let (text, commands) = fill("- A: {a}\n- B: {b}, {key:x} or {a}", &key);
        assert_eq!(text, "- A: <a>\n- B: has no key, <key:x> or <a>");
        assert_eq!(commands, [["a".to_owned()], ["b".to_owned()]]);
    }

    #[test]
    fn every_help_names_commands_that_exist() {
        for topic in TOPICS {
            let (text, [with, _]) = fill(guides::guide(topic), &|_| Some("K".into()));
            assert!(text.starts_with("# "), "{topic:?}");
            assert!(!text.contains(['{', '}']), "{topic:?}");
            for id in with {
                let known = COMMANDS.iter().any(|entry| entry.0 == id);
                assert!(known, "{topic:?} {id}");
            }
        }
    }
}
