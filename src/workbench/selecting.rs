//! Settings for selections that commands use and change: columns in place of
//! lines, the key that adds cursors with the mouse, and how many there can be.
use super::*;

pub(super) const COLUMNS: &str = "editor.action.toggleColumnSelection";
pub(super) const MODIFIER: &str = "workbench.action.toggleMultiCursorModifier";
const COLUMNS_KEY: &str = "editor.columnSelection";
const MODIFIER_KEY: &str = "editor.multiCursorModifier";

/// Keys that select columns while the setting asks for it.
pub(crate) const COLUMN_KEYS: &[(&str, &str)] = &[
    ("cursorColumnSelectLeft", "shift-left"),
    ("cursorColumnSelectRight", "shift-right"),
    ("cursorColumnSelectUp", "shift-up"),
    ("cursorColumnSelectDown", "shift-down"),
    ("cursorColumnSelectPageUp", "shift-pageup"),
    ("cursorColumnSelectPageDown", "shift-pagedown"),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, COLUMNS | MODIFIER)
}

impl settings::Settings {
    pub(super) fn selects_columns(&self, path: Option<&Path>, language: &str) -> bool {
        self.at(path, COLUMNS_KEY, language) == true
    }

    /// Whether Ctrl or Cmd adds a cursor, and Alt opens a link.
    pub(super) fn adds_with_secondary(&self, path: Option<&Path>, language: &str) -> bool {
        self.at(path, MODIFIER_KEY, language) == "ctrlCmd"
    }

    pub(super) fn most_cursors(&self, path: Option<&Path>, language: &str) -> usize {
        let limit = self.at(path, "editor.multiCursorLimit", language).as_u64();
        limit.map_or(10_000, |limit| limit.clamp(1, 100_000) as usize)
    }
}

impl Workbench {
    /// The file and the language of an open editor.
    pub(super) fn scope_of(&self, editor: &Entity<EditorState>) -> Option<(Option<&Path>, &str)> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Doc(doc) if doc.editor == *editor => Some((doc.path.as_deref(), doc.language())),
            Tab::Virtual(doc) if doc.editor == *editor => Some((None, doc.language.as_str())),
            Tab::Search(page) if page.doc.editor == *editor => {
                Some((page.path(), page.doc.language()))
            }
            Tab::Notebook(book) | Tab::Twin(book) => {
                let doc = book.texts().find(|doc| doc.editor == *editor)?;
                Some((doc.place(), doc.language()))
            }
            _ => None,
        })
    }

    pub(super) fn selects_columns(&self, editor: &Entity<EditorState>) -> bool {
        self.scope_of(editor)
            .is_some_and(|(path, language)| self.settings.selects_columns(path, language))
    }

    /// Whether the settings let Ctrl or Cmd add a cursor in most editors.
    pub(super) fn adds_with_secondary(&self) -> bool {
        self.settings.adds_with_secondary(None, "")
    }

    pub(super) fn selecting_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let (key, value) = if id == COLUMNS {
            let old = self.settings.selects_columns(None, "");
            (COLUMNS_KEY, json!(!old))
        } else {
            let value = if self.adds_with_secondary() {
                "alt"
            } else {
                "ctrlCmd"
            };
            (MODIFIER_KEY, json!(value))
        };
        let editor = self.tabs.get(self.active).and_then(Tab::editor).cloned();
        let columns = |app: &Self| editor.as_ref().map(|editor| app.selects_columns(editor));
        let old = columns(self);
        // Settings for a language or a folder keep their own value.
        self.write_preference(self.settings.workspace.get(key).is_some(), key, value, cx)?;
        let new = columns(self);
        if let Some(on) = new.filter(|_| new != old) {
            self.convert_columns(on, w, cx);
        }
        cx.notify();
        Ok(())
    }

    /// Keep the first cursors if there are more than the setting allows.
    pub(super) fn limit_cursors(
        &mut self,
        editor: &Entity<EditorState>,
        limit: usize,
        cx: &mut Context<Self>,
    ) {
        editor.update(cx, |state, cx| {
            let mut selections = state.selections();
            selections.truncate(limit);
            state.set_selections(selections, cx);
        });
        self.message("info", limited(limit), cx);
    }
}

pub(super) fn limited(limit: usize) -> String {
    format!(
        "The number of cursors has been limited to {limit}. Find and replace can make larger \
         changes, and editor.multiCursorLimit allows more cursors."
    )
}

pub(super) fn preferences() -> impl Iterator<Item = host::Preference> {
    fonts::typed(vec![
        (
            "editor.multiCursorLimit",
            "Editor · Multi Cursor Limit",
            "The most cursors that one editor can have.",
            json!(10_000),
            Some((1., 100_000.)),
        ),
        (
            "editor.selectionHighlightMaxLength",
            "Editor · Selection Highlight Max Length",
            "Mark other places with the selected text only if it is not longer than this number of characters. With 0 there is no limit.",
            json!(200),
            Some((0., f64::from(i32::MAX))),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_change_how_cursors_are_added() {
        let mut settings = settings::Settings::default();
        assert_eq!(settings.most_cursors(None, ""), 10_000);
        assert!(!settings.selects_columns(None, "") && !settings.adds_with_secondary(None, ""));
        settings.user = json!({
            "editor.multiCursorLimit": 0, "editor.multiCursorModifier": "ctrlCmd",
            "[rust]": {"editor.columnSelection": true, "editor.multiCursorLimit": 3}
        });
        assert_eq!(settings.most_cursors(None, ""), 1);
        assert_eq!(settings.most_cursors(None, "rust"), 3);
        assert!(settings.adds_with_secondary(None, "rust"));
        assert!(settings.selects_columns(None, "rust") && !settings.selects_columns(None, ""));
    }
}
