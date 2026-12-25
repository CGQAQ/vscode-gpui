//! Long lines that go on in the next row: the setting for it, and a choice
//! for one file that lasts until it is closed.
use super::*;
pub(super) mod column;

pub(super) const COMMAND: &str = "wrap";
const KEY: &str = "editor.wordWrap";

impl settings::Settings {
    pub(super) fn wraps(&self, path: Option<&Path>, language: &str) -> bool {
        match self.at(path, KEY, language) {
            Value::Bool(on) => *on,
            value => matches!(value.as_str(), Some("on" | "wordWrapColumn" | "bounded")),
        }
    }
}

/// The next choice for a file. A second one goes back to the setting.
fn toggled(choice: Option<bool>, usual: bool) -> Option<bool> {
    choice.is_none().then_some(!usual)
}

impl Workbench {
    /// The choice for a text from an extension.
    pub(super) fn virtual_wrap(&self, editor: &Entity<EditorState>) -> Option<bool> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Virtual(doc) if doc.editor == *editor => doc.wraps,
            // The other texts of a merge wrap like its result.
            Tab::Doc(doc) if self.is_beside_result(doc, editor) => doc.wraps,
            _ => None,
        })
    }

    /// Whether the text in front wraps, if there is one.
    pub(super) fn active_wraps(&self) -> Option<bool> {
        self.wraps_at(self.front_index())
    }

    fn wraps_at(&self, ix: usize) -> Option<bool> {
        if let Some(Tab::Notebook(book)) = self.tabs.get(ix) {
            // Each cell has its own choice.
            let doc = book.text()?;
            let usual = || self.settings.wraps(book.path.as_deref(), doc.language());
            return Some(doc.wraps.unwrap_or_else(usual));
        }
        if let Some(Tab::Virtual(doc)) = self.tabs.get(ix) {
            let usual = || self.settings.wraps(None, &doc.language);
            return Some(doc.wraps.unwrap_or_else(usual));
        }
        let doc = self.tabs[self.text_index(ix)?].own_text()?;
        let usual = || self.settings.wraps(doc.path.as_deref(), doc.language());
        Some(doc.wraps.unwrap_or_else(usual))
    }

    pub(super) fn toggle_wrap(&mut self, ix: usize, cx: &mut Context<Self>) {
        // Both sides of a comparison wrap.
        let ix = self.groups.outer(ix);
        let Some(wraps) = self.wraps_at(ix) else {
            if matches!(self.tabs.get(ix), Some(Tab::Diff(..) | Tab::Changes(_))) {
                self.wrap = !self.wrap;
                cx.notify();
            }
            return;
        };
        let ix = self.model_index(ix).unwrap_or(ix);
        if self.tabs[ix].text().is_some_and(|doc| doc.large) {
            return;
        }
        let choice = match &mut self.tabs[ix] {
            Tab::Virtual(doc) => &mut doc.wraps,
            tab => match tab.text_mut() {
                Some(doc) => &mut doc.wraps,
                None => return,
            },
        };
        *choice = toggled(*choice, wraps);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_or_folder_can_wrap_on_its_own() {
        let mut settings = settings::Settings::default();
        assert!(!settings.wraps(None, ""));
        settings.user = json!({KEY: "on", "[rust]": {KEY: "off"}});
        assert!(settings.wraps(None, "") && !settings.wraps(None, "rust"));
        settings.workspace = json!({KEY: "off", "[markdown]": {KEY: "bounded"}});
        assert!(!settings.wraps(None, "") && settings.wraps(None, "markdown"));
        let folder = PathBuf::from("/notes");
        settings.folders = vec![(folder.clone(), json!({KEY: "wordWrapColumn"}))];
        assert!(settings.wraps(Some(&folder.join("a.txt")), ""));
        // As in old settings of VS Code.
        settings.workspace = json!({KEY: true});
        assert!(settings.wraps(None, ""));
        settings.workspace = json!({KEY: "sideways"});
        assert!(!settings.wraps(None, ""));
    }

    #[test]
    fn a_second_choice_goes_back_to_the_setting() {
        assert_eq!(toggled(None, false), Some(true));
        assert_eq!(toggled(None, true), Some(false));
        assert_eq!(toggled(Some(true), true), None);
        assert_eq!(toggled(Some(false), true), None);
    }
}
