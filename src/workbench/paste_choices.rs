//! The button below what was pasted or dropped. It offers the other ways to
//! insert the same thing, as long as nothing else changes.
use super::*;
use gpui::{App, Keystroke, OperatingSystem};
use std::ops::Range;

pub(super) const PASTE: &str = "editor.changePasteType";
pub(super) const DROP: &str = "editor.changeDropType";
pub(super) const HIDE_PASTE: &str = "editor.hidePasteWidget";
pub(super) const HIDE_DROP: &str = "editor.hideDropWidget";
const PASTE_SELECTOR: &str = "editor.pasteAs.showPasteSelector";
const DROP_SELECTOR: &str = "editor.dropIntoEditor.showDropSelector";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, PASTE | DROP | HIDE_PASTE | HIDE_DROP)
}

/// They only work while the button is there.
pub(super) fn keys(os: OperatingSystem) -> [(&'static str, &'static str); 4] {
    let change = match os {
        OperatingSystem::Mac => "cmd-.",
        _ => "ctrl-.",
    };
    [
        (PASTE, change),
        (HIDE_PASTE, "escape"),
        (DROP, change),
        (HIDE_DROP, "escape"),
    ]
}

pub(super) struct Choices {
    pub editor: Entity<EditorState>,
    pub drop: bool,
    /// Where the inserted text ends.
    pub at: usize,
    version: u64,
    selections: Vec<(Range<usize>, bool)>,
}

/// An extension still works on what was pasted or dropped here.
pub(super) struct Wait {
    id: u64,
    pub editor: Entity<EditorState>,
    pub at: usize,
    pub title: SharedString,
}

/// What happens at the sign, and what a click does.
fn wait_title(place: &host::TransferPlace) -> String {
    let title = match (&place.edit, place.drop) {
        (Some(edit), false) => {
            let text = format!("Resolving paste edit for '{edit}'. Click to cancel");
            phrase(&text).into_owned()
        }
        (_, true) => say("Running drop handlers. Click to cancel").to_owned(),
        (None, false) => {
            say("Running paste handlers. Click to cancel and do basic paste").to_owned()
        }
    };
    // The names of extensions can have line breaks.
    title.replace(['\r', '\n'], " ")
}

/// Which command a key means.
fn meaning(key: &Keystroke, drop: bool, os: OperatingSystem) -> Option<&'static str> {
    let wanted = |id| matches!(id, DROP | HIDE_DROP) == drop;
    keys(os).into_iter().find_map(|(id, keys)| {
        let keys = Keystroke::parse(keys).ok()?;
        (wanted(id) && key.key == keys.key && key.modifiers == keys.modifiers).then_some(id)
    })
}

impl Workbench {
    /// Whether the button may appear after a paste or a drop into this text.
    pub(super) fn offers_choices(&self, drop: bool, path: Option<&Path>, language: &str) -> bool {
        let key = if drop { DROP_SELECTOR } else { PASTE_SELECTOR };
        self.settings.at(path, key, language) != "never"
    }

    pub(super) fn show_choices(&mut self, path: &Path, drop: bool, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        self.extension_paste.choices = doc.filter(|doc| doc.key() == Some(path)).map(|doc| {
            let editor = doc.editor.read(cx);
            Choices {
                editor: doc.editor.clone(),
                drop,
                at: editor.cursor(),
                version: doc.version,
                selections: editor.selections(),
            }
        });
        cx.notify();
    }

    /// Shows where an extension works and what a click does, or no longer.
    pub(super) fn show_wait(
        &mut self,
        id: u64,
        place: Option<host::TransferPlace>,
        cx: &mut Context<Self>,
    ) {
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let wait = place.and_then(|place| {
            let doc = doc.filter(|doc| doc.key() == Some(&*place.path))?;
            Some(Wait {
                id,
                editor: doc.editor.clone(),
                at: place.position.byte(doc.editor.read(cx).text()),
                title: wait_title(&place).into(),
            })
        });
        let known = &mut self.extension_paste.wait;
        if wait.is_some() || known.as_ref().is_some_and(|known| known.id == id) {
            *known = wait;
            cx.notify();
        }
    }

    /// The user doesn't want to wait for the extension.
    pub(super) fn stop_wait(&mut self, cx: &mut Context<Self>) {
        if self.extension_paste.wait.take().is_some() {
            self.send(json!({"type":"stopTransfer"}));
            cx.notify();
        }
    }

    /// The button is gone when the cursor moves or the text changes.
    pub(super) fn sync_choices(&mut self, cx: &App) {
        let Some(choices) = &self.extension_paste.choices else {
            return;
        };
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let same = doc.is_some_and(|doc| {
            doc.editor == choices.editor
                && doc.version == choices.version
                && doc.editor.read(cx).selections() == choices.selections
        });
        if !same {
            self.extension_paste.choices = None;
        }
    }

    pub(super) fn change_inserted(&mut self, cx: &mut Context<Self>) {
        self.sync_choices(cx);
        let Some(choices) = &self.extension_paste.choices else {
            return;
        };
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        if let Some(path) = doc.and_then(|doc| doc.key()) {
            let event = json!({"type":"changeTransfer", "path":path, "version":choices.version});
            self.send(event);
        }
    }

    pub(super) fn choices_command(&mut self, id: &str, cx: &mut Context<Self>) {
        let shown = |drop| {
            let choices = self.extension_paste.choices.as_ref();
            choices.is_some_and(|choices| choices.drop == drop)
        };
        if !shown(matches!(id, DROP | HIDE_DROP)) {
            return;
        }
        if matches!(id, PASTE | DROP) {
            self.change_inserted(cx);
        } else {
            self.extension_paste.choices = None;
            cx.notify();
        }
    }

    pub(super) fn choices_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.sync_choices(cx);
        let Some(choices) = &self.extension_paste.choices else {
            return false;
        };
        let has_keys = choices.editor.focus_handle(cx).is_focused(w);
        let Some(id) = meaning(key, choices.drop, cx.platform_info().os) else {
            return false;
        };
        if !has_keys || w.has_pending_keystrokes() || self.takes_key(id, key, w, cx) {
            return false;
        }
        self.choices_command(id, cx);
        true
    }

    /// For conditions of shortcuts.
    pub(super) fn has_choices(&self, drop: bool) -> bool {
        let choices = self.extension_paste.choices.as_ref();
        choices.is_some_and(|choices| choices.drop == drop)
    }
}

pub(super) fn preferences() -> impl Iterator<Item = host::Preference> {
    let row = |key: &str, title: &str, help: &str| host::Preference {
        key: key.into(),
        title: format!("Editor · {title}"),
        help: help.into(),
        scope: "language-overridable".into(),
        ..Default::default()
    };
    let kinds = |key, title, help| host::Preference {
        default: json!([]),
        kind: "array".into(),
        collection: Some(Box::new(host::PreferenceCollection {
            entry: Some(host::Preference {
                kind: "string".into(),
                default: json!(""),
                ..Default::default()
            }),
            ..Default::default()
        })),
        ..row(key, title, help)
    };
    [
        host::Preference {
            default: json!(true),
            kind: "boolean".into(),
            ..row(
                "editor.pasteAs.enabled",
                "Paste As",
                "Extensions can change what you paste, for example to add imports.",
            )
        },
        host::Preference {
            default: json!("afterPaste"),
            kind: "string".into(),
            choices: vec![json!("afterPaste"), json!("never")],
            ..row(
                PASTE_SELECTOR,
                "Paste As: Show Paste Selector",
                "Show a button below what you pasted if there are other ways to paste it.",
            )
        },
        kinds(
            "editor.pasteAs.preferences",
            "Paste As: Preferences",
            "The kinds of paste actions to take, such as text.updateImports. The first one that exists wins.",
        ),
        kinds(
            "editor.dropIntoEditor.preferences",
            "Drop Into Editor: Preferences",
            "The kinds of drop actions to take, such as uri.path.relative. The first one that exists wins.",
        ),
    ]
    .into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_says_what_a_click_does() {
        let mut place = host::TransferPlace::default();
        let paste = "Running paste handlers. Click to cancel and do basic paste";
        assert_eq!(wait_title(&place), paste);
        place.edit = Some("As a\nlink".into());
        let link = "Resolving paste edit for 'As a link'. Click to cancel";
        assert_eq!(wait_title(&place), link);
        place.drop = true;
        assert_eq!(wait_title(&place), "Running drop handlers. Click to cancel");
    }

    #[test]
    fn the_same_keys_change_what_was_pasted_or_dropped() {
        let read = |keys, drop, os| meaning(&Keystroke::parse(keys).unwrap(), drop, os);
        use OperatingSystem::{Linux, Mac, Windows};
        assert_eq!(read("ctrl-.", false, Windows), Some(PASTE));
        assert_eq!(read("ctrl-.", true, Linux), Some(DROP));
        assert_eq!(read("ctrl-.", true, Mac), None);
        assert_eq!(read("cmd-.", true, Mac), Some(DROP));
        assert_eq!(read("escape", false, Mac), Some(HIDE_PASTE));
        assert_eq!(read("shift-escape", false, Windows), None);
        assert_eq!(read(".", false, Windows), None);
        assert!(keys(Windows).iter().all(|(id, _)| handles(id)));
    }
}
