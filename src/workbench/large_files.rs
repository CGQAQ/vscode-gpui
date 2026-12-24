//! Files that are too long for colors, folding and other features that read
//! the whole text. A message says so once a file shows.
use super::*;
use notices::model::{Act, Button, Level, Notice};
use notices::text::Text;
use std::collections::HashSet;

const KEY: &str = "editor.largeFileOptimizations";
/// The name under which "Don't Show Again" is remembered.
const HELP_ID: &str = "editor.contrib.largeFileOptimizationsWarner";
const NEVER: &str = "Don't Show Again";
pub(super) const FORCE: &str = "Forcefully Enable Features";
pub(super) const REOPEN: &str = "Please reopen file in order for this setting to take effect.";

/// The texts whose message was shown.
#[derive(Default)]
pub(super) struct LargeFiles(HashSet<gpui::EntityId>);

fn message(name: &str) -> String {
    format!(
        "{name}: tokenization, wrapping, folding, codelens, word highlighting and sticky scroll have been turned off for this large file in order to reduce memory usage and avoid freezing or crashing."
    )
}

impl settings::Settings {
    /// Whether a text goes without the features that take long for it.
    pub(super) fn is_large(&self, path: Option<&Path>, language: &str, text: &str) -> bool {
        let set = self.at(path, KEY, language);
        document::is_large(text) && set != false && set != "false"
    }
}

impl Workbench {
    pub(super) fn sync_large_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let open = |id: &gpui::EntityId| {
            let mut texts = self.tabs.iter().filter_map(Tab::text);
            texts.any(|doc| doc.large && doc.editor.entity_id() == *id)
        };
        let gone: Vec<_> = (self.large_files.0.iter().copied())
            .filter(|id| !open(id))
            .collect();
        let new: Vec<_> = (self.shown_texts().filter(|doc| doc.large))
            .map(|doc| (doc.editor.entity_id(), doc.title.clone()))
            .filter(|(id, _)| !self.large_files.0.contains(id))
            .collect();
        for id in gone {
            self.large_files.0.remove(&id);
        }
        for (id, title) in new {
            self.large_files.0.insert(id);
            if self.is_hidden_for_good(HELP_ID) {
                continue;
            }
            let button = |label: &str, answer| Button {
                label: label.into(),
                act: Act::LargeFile(answer),
            };
            let notice = Notice::new(Level::Info, Text::plain(phrase(&message(&title))))
                .with_buttons(vec![button(NEVER, NEVER), button(FORCE, FORCE)]);
            // The window is being drawn.
            cx.defer_here(w, move |app, _, cx| {
                app.post(notice, cx);
            });
        }
    }

    pub(super) fn answer_large_file(&mut self, answer: &str, cx: &mut Context<Self>) {
        if answer == NEVER {
            return self.hide_for_good(HELP_ID, cx);
        }
        self.set_preference(false, KEY, json!(false), cx);
        if self.settings.user[KEY] == false {
            self.message("info", REOPEN, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_keeps_the_features_of_a_large_file() {
        let mut settings = settings::Settings::default();
        let text = "\n".repeat(400_000);
        assert!(settings.is_large(None, "log", &text));
        assert!(!settings.is_large(None, "log", "short"));
        settings.user = json!({"[log]": {KEY: false}});
        assert!(!settings.is_large(None, "log", &text) && settings.is_large(None, "rust", &text));
        // As in old settings of VS Code.
        settings.user = json!({KEY: "false"});
        assert!(!settings.is_large(None, "rust", &text));
    }
}
