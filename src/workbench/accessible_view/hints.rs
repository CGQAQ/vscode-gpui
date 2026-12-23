//! What a screen reader says about help and texts that are there. Each kind of
//! hint has a setting under `accessibility.verbosity`.
use super::*;
use std::ops::Range;

const DIFF_ACTIVE: &str = "accessibility.verbosity.diffEditorActive";
const EMPTY: &str = "accessibility.verbosity.emptyEditorHint";
const SUGGESTION: &str = "editor.screenReaderAnnounceInlineSuggestion";

/// Notifications that can be read later.
const NOTICES: usize = 50;

/// What the user has heard about already.
#[derive(Default)]
pub(super) struct Last {
    topic: Option<Topic>,
    diff: Option<u64>,
    empty: Option<gpui::EntityId>,
    hover: Option<(gpui::EntityId, Range<usize>)>,
}

/// Set a value. Tells whether it is another one.
fn changes<T: PartialEq>(last: &mut Option<T>, now: Option<T>) -> bool {
    let new = *last != now;
    *last = now;
    new && last.is_some()
}

impl Workbench {
    /// Whether the user wants the hints of a setting.
    pub(super) fn verbose(&self, setting: &str) -> bool {
        self.settings.get(setting, "") != false
    }

    /// "Press Alt+F1 for help", or how to do it without a key.
    fn way_to(&self, id: &'static str, what: &str, cx: &App) -> String {
        let keys = self.key_names(cx.platform_info().os);
        match self.key_of(&keys, id, cx) {
            Some(key) => format!("Press {key} {what}."),
            None => {
                let title = COMMANDS.iter().find(|entry| entry.0 == id);
                let title = title.map_or(id, |entry| entry.1);
                format!("Run {title} {what}.")
            }
        }
    }

    fn hint(&self, topic: Topic, cx: &App) -> Option<String> {
        self.verbose(topic.verbosity()?).then(|| match topic {
            Topic::Hover | Topic::Suggestion | Topic::Notification => {
                self.way_to(VIEW, "to read it as a text", cx)
            }
            _ => self.way_to(HELP, "for help", cx),
        })
    }

    /// What the view is, and how to leave it and to find out more.
    pub(super) fn reading_label(&self, shown: &Shown, cx: &App) -> String {
        let mut label = format!("{}. Press Escape to close.", shown.title());
        if !shown.verbosity().is_none_or(|key| self.verbose(key)) {
            return label;
        }
        if shown.pages.len() > 1 {
            label.push_str(&format!(" {}", self.way_to(NEXT, "for the next one", cx)));
        }
        if !shown.help {
            label.push_str(&format!(" {}", self.way_to(HELP, "for help", cx)));
        }
        label
    }

    pub(super) fn sync_hints(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.reader_optimized() {
            self.accessible.hints = Last::default();
            return;
        }
        if self.picker.is_some() || self.accessible.shown.is_some() {
            return;
        }
        let topic = self.accessible_topic(w, cx);
        let compared = self.active_comparison().map(|diff| diff.version);
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        let empty = editor.filter(|editor| self.has_empty_hint(editor, cx));
        let empty = empty.map(Entity::entity_id);
        let card = self.hovers.card.as_ref();
        let hover = card.map(|card| (card.editor.entity_id(), card.anchor.clone()));

        let mut said = vec![];
        if changes(&mut self.accessible.hints.diff, compared) && self.verbose(DIFF_ACTIVE) {
            said.push("This is a comparison of two texts.".to_owned());
        }
        if changes(&mut self.accessible.hints.topic, Some(topic)) {
            let hint = self.hint(topic, cx);
            said.extend(hint.map(|hint| format!("{}. {hint}", topic.name())));
        }
        if changes(&mut self.accessible.hints.empty, empty) && self.verbose(EMPTY) {
            let way = self.way_to("languageMode", "to choose a language", cx);
            said.push(format!("The editor is empty. {way} Or start typing."));
        }
        if changes(&mut self.accessible.hints.hover, hover) {
            let hint = self.hint(Topic::Hover, cx);
            said.extend(hint.map(|hint| format!("Hover. {hint}")));
        }
        for text in said {
            self.announce(text, cx);
        }
    }

    /// A notification is there. It stays readable after it is gone.
    pub(in crate::workbench) fn noticed(
        &mut self,
        level: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let level = match level {
            "error" => "Error",
            "warn" => "Warning",
            _ => "Info",
        };
        let notices = &mut self.accessible.notices;
        notices.push_front((level.to_owned(), text.to_owned()));
        notices.truncate(NOTICES);
        if self.reader_optimized() {
            let hint = self.hint(Topic::Notification, cx).unwrap_or_default();
            self.announce(format!("{level}: {text} {hint}").trim_end().to_owned(), cx);
        }
    }

    /// An inline suggestion is there and would make this line.
    pub(in crate::workbench) fn suggested(&mut self, line: &str, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let path = doc.and_then(|doc| doc.path.as_deref());
        let language = doc.map_or("", |doc| doc.language());
        let wanted = self.settings.at(path, SUGGESTION, language) != false;
        if self.reader_optimized() && wanted {
            let hint = self.hint(Topic::Suggestion, cx).unwrap_or_default();
            let text = format!("Suggestion: {} {hint}", line.trim());
            self.announce(text.trim_end().to_owned(), cx);
        }
    }

    /// Turn the hints about what is shown off.
    pub(super) fn stop_hints(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let shown = self.accessible.shown.as_ref();
        let Some(setting) = shown.and_then(|shown| shown.verbosity()) else {
            return;
        };
        if !self.verbose(setting) {
            return;
        }
        if let Err(error) = self.write_preference(false, setting, json!(false), cx) {
            let text = format!("Could not change {setting}. {error:#}");
            return self.message("error", text, cx);
        }
        self.announce("There are no more hints about this.", cx);
        // The help would still offer what is done now.
        if self
            .accessible
            .shown
            .as_ref()
            .is_some_and(|shown| shown.help)
        {
            self.close_accessible(true, w, cx);
            self.show_accessible_help(w, cx);
        }
    }
}

#[test]
fn only_something_new_is_a_change() {
    let mut last = None;
    assert!(changes(&mut last, Some(1)));
    assert!(!changes(&mut last, Some(1)));
    assert!(changes(&mut last, Some(2)));
    assert!(!changes(&mut last, None));
    assert!(changes(&mut last, Some(2)));
}
