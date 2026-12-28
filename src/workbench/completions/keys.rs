//! The commands that work on suggestions, their keys, and what conditions of
//! key bindings can ask.
use super::*;
use gpui::px;
use gpui::{Keystroke, OperatingSystem};

/// Every key while suggestions can use it. Several commands can share a key
/// because at most one of them is allowed at a time.
pub(in crate::workbench) fn keys(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    let pick = move |on_mac, other| if mac { on_mac } else { other };
    let both = [
        ("acceptSelectedSuggestion", "enter"),
        ("acceptSelectedSuggestion", "tab"),
        ("acceptAlternativeSelectedSuggestion", "shift-enter"),
        ("acceptAlternativeSelectedSuggestion", "shift-tab"),
        ("hideSuggestWidget", "escape"),
        ("hideSuggestWidget", "shift-escape"),
        ("selectNextSuggestion", "down"),
        ("selectNextSuggestion", pick("cmd-down", "ctrl-down")),
        ("selectPrevSuggestion", "up"),
        ("selectPrevSuggestion", pick("cmd-up", "ctrl-up")),
        ("selectNextPageSuggestion", "pagedown"),
        (
            "selectNextPageSuggestion",
            pick("cmd-pagedown", "ctrl-pagedown"),
        ),
        ("selectPrevPageSuggestion", "pageup"),
        (
            "selectPrevPageSuggestion",
            pick("cmd-pageup", "ctrl-pageup"),
        ),
        ("focusSuggestion", "ctrl-space"),
        ("focusSuggestion", pick("cmd-i", "ctrl-i")),
        ("toggleSuggestionDetails", "ctrl-space"),
        ("toggleSuggestionDetails", pick("cmd-i", "ctrl-i")),
        ("toggleExplainMode", pick("cmd-/", "ctrl-/")),
        ("toggleSuggestionFocus", "ctrl-alt-space"),
        ("suggestWidgetCopy", pick("cmd-c", "ctrl-c")),
        ("insertBestCompletion", "tab"),
        ("insertNextSuggestion", "tab"),
        ("insertPrevSuggestion", "shift-tab"),
        ("insertSnippet", "tab"),
    ];
    let own: &[_] = match os {
        OperatingSystem::Mac => &[
            ("selectNextSuggestion", "ctrl-n"),
            ("selectPrevSuggestion", "ctrl-p"),
        ],
        OperatingSystem::Windows => &[("suggestWidgetCopy", "ctrl-insert")],
        _ => &[],
    };
    both.into_iter()
        .chain(own.iter().copied())
        .chain(fields::KEYS)
}

/// More keys that ask for suggestions in the editor.
pub fn trigger_keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let keys: &[_] = match os {
        OperatingSystem::Mac => &["cmd-i", "alt-escape"],
        _ => &["ctrl-i"],
    };
    keys.iter().map(|key| ("complete", *key))
}

/// Commands that mean nothing without a list or a place to complete.
pub(in crate::workbench) fn list_only(id: &str) -> bool {
    matches!(
        id,
        "acceptSelectedSuggestion"
            | "acceptSelectedSuggestionOnEnter"
            | "acceptAlternativeSelectedSuggestion"
            | "hideSuggestWidget"
            | "selectNextSuggestion"
            | "selectNextPageSuggestion"
            | "selectLastSuggestion"
            | "selectPrevSuggestion"
            | "selectPrevPageSuggestion"
            | "selectFirstSuggestion"
            | "focusSuggestion"
            | "focusAndAcceptSuggestion"
            | "toggleSuggestionDetails"
            | "toggleExplainMode"
            | "toggleSuggestionFocus"
            | "suggestWidgetCopy"
            | "insertBestCompletion"
            | "insertNextSuggestion"
            | "insertPrevSuggestion"
            | "insertSnippet"
    ) || fields::handles(id)
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    id == "editor.action.resetSuggestSize" || list_only(id)
}

#[derive(Clone, Debug, Default)]
pub(in crate::workbench) struct Context {
    visible: bool,
    /// Values of a snippet field.
    choice: bool,
    focused: bool,
    multiple: bool,
    details: bool,
    details_focused: bool,
    makes_edit: bool,
    on_enter: bool,
    two_ranges: bool,
    resolves: bool,
    replaces: bool,
    /// Tab completes words.
    tab: bool,
    ends_word: bool,
    others: bool,
    prefix: bool,
    snippet: fields::Fields,
}

impl Context {
    pub fn get(&self, key: &str) -> Option<&'static str> {
        let yes = match key {
            "suggestWidgetVisible" => self.visible,
            "suggestWidgetHasFocusedSuggestion" => self.focused,
            "suggestWidgetMultipleSuggestions" => self.multiple,
            "suggestWidgetDetailsVisible" => self.details,
            "suggestWidgetDetailsFocused" => self.details_focused,
            "suggestionMakesTextEdit" => self.makes_edit,
            "acceptSuggestionOnEnter" => self.on_enter,
            "suggestionHasInsertAndReplaceRange" => self.two_ranges,
            "suggestionCanResolve" => self.resolves,
            "suggestionInsertMode" => {
                return Some(if self.replaces { "replace" } else { "insert" });
            }
            "atEndOfWord" => self.tab && self.ends_word,
            "hasOtherSuggestions" => self.others,
            "hasSnippetCompletions" => self.prefix,
            "hasNextTabstop" => self.snippet.next,
            "hasPrevTabstop" => self.snippet.previous,
            "inSnippetChoice" => self.snippet.choice,
            _ => return None,
        };
        Some(if yes { "true" } else { "false" })
    }

    /// Whether a command does something now.
    fn allows(&self, id: &str) -> bool {
        let tab = self.tab && !self.visible && !self.snippet.on;
        match id {
            "acceptSelectedSuggestion"
            | "acceptSelectedSuggestionOnEnter"
            | "acceptAlternativeSelectedSuggestion"
            | "toggleSuggestionDetails" => self.visible && self.focused,
            "selectNextSuggestion"
            | "selectPrevSuggestion"
            | "selectNextPageSuggestion"
            | "selectPrevPageSuggestion"
            | "selectFirstSuggestion"
            | "selectLastSuggestion" => self.visible && (self.multiple || !self.focused),
            "focusSuggestion" | "focusAndAcceptSuggestion" => self.visible && !self.focused,
            "hideSuggestWidget" | "toggleExplainMode" | "toggleSuggestionFocus" => self.visible,
            "suggestWidgetCopy" => self.details_focused,
            "insertBestCompletion" => tab && self.ends_word && !self.others,
            "insertNextSuggestion" | "insertPrevSuggestion" => tab && self.others,
            "insertSnippet" => self.prefix && !self.snippet.on && !self.visible,
            _ => false,
        }
    }

    /// The command of a key.
    fn command(&self, key: &Keystroke, os: OperatingSystem) -> Option<&'static str> {
        let pressed = |keys: &str| {
            Keystroke::parse_with_os(keys, os)
                .is_ok_and(|other| other.key == key.key && other.modifiers == key.modifiers)
        };
        keys(os)
            .find(|(id, keys)| self.uses(id, keys) && self.allows(id) && pressed(keys))
            .map(|(id, _)| id)
    }

    /// Whether a command has this key now.
    fn uses(&self, id: &str, keys: &str) -> bool {
        match (id, keys) {
            ("acceptSelectedSuggestion", "enter") => self.on_enter && self.makes_edit,
            // This still goes back to the previous field.
            ("acceptAlternativeSelectedSuggestion", "shift-tab") => !self.choice,
            ("toggleSuggestionDetails" | "toggleExplainMode" | "toggleSuggestionFocus", _) => {
                !self.choice
            }
            _ => true,
        }
    }

    /// The keys of a command, the usual one first.
    pub fn keys_of(&self, wanted: &str, os: OperatingSystem) -> impl Iterator<Item = &'static str> {
        keys(os)
            .filter(move |(id, keys)| *id == wanted && self.uses(id, keys))
            .map(|(_, keys)| keys)
    }
}

impl Workbench {
    pub(in crate::workbench) fn suggest_context(&self, cx: &App) -> Context {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::open_text) else {
            return Context::default();
        };
        let menu = self.completion.menu.as_ref();
        let item = self.completion.focused();
        let choice = self.completion.is_choice();
        let place = self.typing_place(doc, cx);
        let enter = self.suggest_setting(doc, "editor.acceptSuggestionOnEnter");
        let smart = enter == "smart" && menu.is_some_and(|menu| menu.automatic);
        let detail = |item: &Item| item.data.detail.as_ref() != Some(&item.data.label);
        Context {
            visible: menu.is_some(),
            choice,
            focused: item.is_some(),
            multiple: self.completion.rows() > 1,
            details: menu.is_some() && !choice && self.completion.stored.details,
            details_focused: self.completion.panel.focused,
            makes_edit: item.is_some_and(|item| choice || !smart || self.makes_edit(item, doc, cx)),
            on_enter: choice || enter != "off",
            two_ranges: item.is_some_and(|item| item.data.replace.is_some()),
            resolves: item.is_some_and(|item| item.data.more || detail(item)),
            replaces: self.suggest_setting(doc, "editor.suggest.insertMode") == "replace",
            tab: self.tab_goes_on(doc),
            ends_word: place.ends_word(),
            others: self.has_others(),
            prefix: !self.tab_focus.on && self.has_prefix(doc, cx),
            snippet: fields::Fields::of(doc.snippet.as_ref()),
        }
    }

    pub(in crate::workbench) fn completion_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let usable = self
            .suggestion_editor(window, cx)
            .is_some_and(|doc| !doc.editor.read(cx).is_composing());
        // The next key of a chord belongs to that chord.
        if !usable || window.has_pending_keystrokes() {
            return false;
        }
        let context = self.suggest_context(cx);
        let Some(id) = context.command(key, cx.platform_info().os) else {
            return false;
        };
        if self.takes_key(id, key, window, cx) {
            return false;
        }
        let args = match id {
            "insertBestCompletion" => json!({"fallback":"tab"}),
            _ => Value::Null,
        };
        self.suggest_command(id, &args, window, cx)
    }

    /// Runs a command for suggestions. Tells whether it is one.
    pub(in crate::workbench) fn suggest_command(
        &mut self,
        id: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if id == "editor.action.triggerSuggest" && args["auto"] == true {
            self.ask(
                Ask {
                    auto: true,
                    ..Default::default()
                },
                window,
                cx,
            );
            return true;
        }
        if id == "editor.action.resetSuggestSize" {
            self.store_suggestions(|stored| stored.size = None, cx);
            return true;
        }
        if fields::handles(id) {
            self.snippet_command(id, window, cx);
            return true;
        }
        if !list_only(id) {
            return false;
        }
        // Like every command with a condition, it does nothing without it.
        if !self.suggest_context(cx).allows(id) {
            return true;
        }
        match id {
            "acceptSelectedSuggestion" | "acceptSelectedSuggestionOnEnter" => {
                self.accept_focused(false, window, cx);
            }
            "acceptAlternativeSelectedSuggestion" => {
                self.accept_focused(true, window, cx);
            }
            "hideSuggestWidget" => {
                let menu = self.completion.menu();
                let covers = self.completion.covered.is_some();
                let grey = covers || menu.is_some_and(|menu| menu.automatic);
                self.cancel_completion(cx);
                if grey {
                    self.follow_with_inline(window, cx);
                }
            }
            "selectNextSuggestion" => self.step_suggestion(false, window, cx),
            "selectPrevSuggestion" => self.step_suggestion(true, window, cx),
            "selectNextPageSuggestion" => self.page_suggestions(false, window, cx),
            "selectPrevPageSuggestion" => self.page_suggestions(true, window, cx),
            "selectFirstSuggestion" => self.select_suggestion(0, window, cx),
            "selectLastSuggestion" => {
                let last = self.completion.rows().saturating_sub(1);
                self.select_suggestion(last, window, cx);
            }
            "focusSuggestion" => self.select_suggestion(0, window, cx),
            "focusAndAcceptSuggestion" => {
                self.select_suggestion(0, window, cx);
                self.accept_focused(false, window, cx);
            }
            "toggleSuggestionDetails" => self.toggle_details(cx),
            "toggleExplainMode" => {
                if self.completion.focused().is_some() {
                    let panel = &mut self.completion.panel;
                    panel.explain = !panel.explain;
                    if !self.completion.stored.details {
                        self.toggle_details(cx);
                    }
                    cx.notify();
                }
            }
            "toggleSuggestionFocus" => {
                let focused = !self.completion.panel.focused;
                if focused && !self.completion.stored.details {
                    self.toggle_details(cx);
                }
                self.completion.panel.focused = focused && self.completion.stored.details;
                cx.notify();
            }
            "suggestWidgetCopy" => self.copy_details(cx),
            "insertBestCompletion" => self.insert_best(args["fallback"].as_str(), window, cx),
            "insertNextSuggestion" => self.insert_other(false, window, cx),
            "insertPrevSuggestion" => self.insert_other(true, window, cx),
            "insertSnippet" => self.expand_prefix(window, cx),
            _ => {}
        }
        true
    }

    fn step_suggestion(&mut self, back: bool, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let count = self.completion.rows();
        if count == 0 {
            return;
        }
        let at = self.completion.menu.as_ref().and_then(|menu| menu.selected);
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        };
        self.completion.panel.focused = false;
        self.select_suggestion(next, window, cx);
    }

    fn page_suggestions(&mut self, back: bool, window: &mut Window, cx: &mut gpui::Context<Self>) {
        const SCROLL: f32 = 80.;
        if self.completion.panel.focused {
            let scroll = &self.completion.panel.scroll;
            let mut at = scroll.offset();
            at.y += px(if back { SCROLL } else { -SCROLL });
            at.y = at.y.clamp(-scroll.max_offset().y, px(0.));
            scroll.set_offset(at);
            cx.notify();
            return;
        }
        let last = self.completion.rows().saturating_sub(1);
        let page = self.completion.page.get().max(2) - 1;
        let at = self
            .completion
            .menu
            .as_ref()
            .and_then(|menu| menu.selected)
            .unwrap_or(0);
        let next = if back {
            at.saturating_sub(page)
        } else {
            (at + page).min(last)
        };
        self.select_suggestion(next, window, cx);
    }

    fn select_suggestion(&mut self, ix: usize, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if ix >= self.completion.rows() {
            return;
        }
        let Some(menu) = &mut self.completion.menu else {
            return;
        };
        menu.selected = Some(ix);
        menu.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        self.selection_changed(window, cx);
    }

    /// Whether there is more to tell than the list shows.
    pub(in crate::workbench) fn can_expand(&self, item: &Item) -> bool {
        let other = |detail: &Option<String>| {
            detail
                .as_ref()
                .is_some_and(|text| !text.is_empty() && *text != item.data.label)
        };
        match self.completion.details.get(&item.data.id) {
            Some(Details::Known(known)) => {
                let filled =
                    |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
                let Known { details, .. } = &**known;
                filled(&details.text) || filled(&details.markdown) || other(&details.detail)
            }
            _ => item.data.more || other(&item.data.detail),
        }
    }

    pub(in crate::workbench) fn toggle_details(&mut self, cx: &mut gpui::Context<Self>) {
        let open = self.completion.stored.details;
        let useful = self.completion.panel.explain
            || self
                .completion
                .focused()
                .is_some_and(|item| self.can_expand(item));
        if open || useful {
            self.store_suggestions(|stored| stored.details = !open, cx);
        }
        if open {
            self.completion.panel.focused = false;
        }
    }

    fn copy_details(&self, cx: &mut gpui::Context<Self>) {
        let Some(id) = self.completion.focused().map(|item| item.data.id) else {
            return;
        };
        let Some(Details::Known(known)) = self.completion.details.get(&id) else {
            return;
        };
        let selected = known
            .text
            .as_ref()
            .map(|text| text.read(cx).selected_text());
        if let Some(text) = selected.filter(|text| !text.is_empty()) {
            crate::workbench::clipboard::put(gpui::ClipboardItem::new_string(text), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OS: OperatingSystem = OperatingSystem::Windows;

    fn list() -> Context {
        Context {
            visible: true,
            focused: true,
            multiple: true,
            makes_edit: true,
            on_enter: true,
            ..Default::default()
        }
    }

    fn command(context: &Context, keys: &str) -> Option<&'static str> {
        context.command(&Keystroke::parse_with_os(keys, OS).unwrap(), OS)
    }

    #[test]
    fn keys_belong_to_an_open_list_only() {
        let open = list();
        for (keys, id) in [
            ("tab", "acceptSelectedSuggestion"),
            ("enter", "acceptSelectedSuggestion"),
            ("shift-enter", "acceptAlternativeSelectedSuggestion"),
            ("down", "selectNextSuggestion"),
            ("ctrl-up", "selectPrevSuggestion"),
            ("pagedown", "selectNextPageSuggestion"),
            ("escape", "hideSuggestWidget"),
            ("ctrl-space", "toggleSuggestionDetails"),
            ("ctrl-alt-space", "toggleSuggestionFocus"),
        ] {
            assert_eq!(command(&open, keys), Some(id), "{keys}");
            assert_eq!(command(&Context::default(), keys), None, "{keys}");
        }
        assert_eq!(command(&open, "ctrl-c"), None);
        assert_eq!(command(&open, "left"), None);
        assert_eq!(command(&open, "ctrl-tab"), None);
    }

    #[test]
    fn a_list_without_a_selection_leaves_enter_and_tab_to_the_text() {
        let open = Context {
            focused: false,
            ..list()
        };
        assert_eq!(command(&open, "enter"), None);
        assert_eq!(command(&open, "tab"), None);
        assert_eq!(command(&open, "ctrl-space"), Some("focusSuggestion"));
        let one = Context {
            multiple: false,
            ..list()
        };
        assert_eq!(command(&one, "down"), None);
        assert_eq!(
            command(
                &Context {
                    on_enter: false,
                    ..list()
                },
                "enter"
            ),
            None
        );
        assert_eq!(
            command(
                &Context {
                    makes_edit: false,
                    ..list()
                },
                "enter"
            ),
            None
        );
        let choice = Context {
            choice: true,
            ..list()
        };
        assert_eq!(command(&choice, "shift-tab"), None);
        assert_eq!(command(&choice, "tab"), Some("acceptSelectedSuggestion"));
    }

    #[test]
    fn tab_completes_words_and_goes_on_only_when_the_setting_says_so() {
        let end = Context {
            tab: true,
            ends_word: true,
            ..Default::default()
        };
        assert_eq!(command(&end, "tab"), Some("insertBestCompletion"));
        assert_eq!(end.get("atEndOfWord"), Some("true"));
        assert_eq!(
            command(
                &Context {
                    snippet: fields::Fields {
                        on: true,
                        next: true,
                        ..Default::default()
                    },
                    ..end.clone()
                },
                "tab"
            ),
            None
        );
        let more = Context {
            others: true,
            ..end.clone()
        };
        assert_eq!(command(&more, "tab"), Some("insertNextSuggestion"));
        assert_eq!(command(&more, "shift-tab"), Some("insertPrevSuggestion"));
        let off = Context { tab: false, ..end };
        assert_eq!(command(&off, "tab"), None);
        assert_eq!(off.get("atEndOfWord"), Some("false"));
        let prefix = Context {
            prefix: true,
            ..Default::default()
        };
        assert_eq!(command(&prefix, "tab"), Some("insertSnippet"));
    }

    #[test]
    fn every_key_leads_to_a_known_command() {
        for os in [OperatingSystem::Mac, OS, OperatingSystem::Linux] {
            for (id, keys) in keys(os) {
                assert!(list_only(id), "{id}");
                assert!(
                    COMMANDS.iter().any(|(command, _, _)| *command == id),
                    "{id}"
                );
                assert!(Keystroke::parse_with_os(keys, os).is_ok(), "{keys}");
            }
        }
    }
}
