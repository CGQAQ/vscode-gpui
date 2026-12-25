//! What the window says and shows for people who listen to it or who need more
//! contrast: the chosen row of a list, the place of the cursor, watched
//! values, lines below links and views that fade without the keyboard.
use super::*;
use crate::host::{Preference, review_comments::Key as CommentKey};
use gpui::{App, EntityId, Global, WeakFocusHandle};
use std::collections::HashMap;

mod changes;

pub(super) const CURSOR: &str = "editor.action.announceCursorPosition";
/// The key works only while the window serves a screen reader.
pub(crate) const CURSOR_KEYS: (&str, &str, &str) = (
    CURSOR,
    "secondary-alt-shift-g",
    "ScreenReader > CodeTextEditor",
);
pub(super) const CONTEXT: &str = "ScreenReader";

pub(super) const LABEL: &str = "editor.ariaLabel";
const LINKS: &str = "accessibility.underlineLinks";
const TITLE: &str = "accessibility.windowTitleOptimized";
const WATCHED: &str = "accessibility.debugWatchVariableAnnouncements";
const DIM: &str = "accessibility.dimUnfocused.enabled";
const OPACITY: &str = "accessibility.dimUnfocused.opacity";

/// Whether links have a line all the time, not only below the pointer.
struct Underlined(bool);
impl Global for Underlined {}

pub(super) fn underlines(cx: &App) -> bool {
    cx.try_global::<Underlined>().is_some_and(|lines| lines.0)
}

#[derive(Default)]
pub(super) struct State {
    /// Whether some program reads the window.
    asked: bool,
    /// Whether a side bar or the panel has the keyboard, but nothing in it.
    part: bool,
    /// The chosen row that was said last.
    row: Option<String>,
    /// The conversation, and the comment in it, that was said last.
    comment: Option<(CommentKey, Option<u64>)>,
    /// The last values of watched expressions.
    watched: HashMap<String, String>,
    /// How much is left of a view without the keyboard.
    faded: Option<f32>,
    told: changes::Told,
    /// Whether something else than the editors has the keyboard.
    beside: bool,
    terminal: Option<EntityId>,
    focus: Option<WeakFocusHandle>,
}

impl State {
    pub fn asked(&self) -> bool {
        self.asked
    }

    pub fn in_part(&self) -> bool {
        self.part
    }

    /// A value of a watched expression has come. Tells whether it is another
    /// one than before.
    fn has_changed(&mut self, item: &host::debug::Variable) -> bool {
        let last = self.watched.insert(item.name.clone(), item.value.clone());
        last.as_ref() != Some(&item.value)
    }
}

/// The part that stays visible, for a value of the setting.
fn opacity(setting: &Value) -> f32 {
    let value = setting.as_f64().unwrap_or(0.75) as f32;
    value.clamp(0.2, 1.)
}

/// "3 of 20" after the row itself.
fn row_words(parts: &[&str], index: usize, count: usize) -> String {
    let place = format!("{} of {count}", index + 1);
    view::roles::words(parts.iter().copied().chain([&*place]))
}

impl Workbench {
    pub(super) fn refresh_links(&self, cx: &mut App) {
        let lines = self.settings.get(LINKS, "") == true;
        if underlines(cx) != lines {
            cx.set_global(Underlined(lines));
            cx.refresh_windows();
        }
        theme::set_page_option("links", json!(lines), cx);
    }

    /// Says a text of the app, which can have names in it, in its language.
    pub(super) fn speak(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.reader_optimized() {
            self.announce(locale::phrase(text).into_owned(), cx);
        }
    }

    /// Where a list has taken the cursor of the editor.
    pub(super) fn say_line(&mut self, at: Pos, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let line = doc.and_then(|doc| doc.text.lines().nth(at.line));
        if let Some(line) = line.filter(|_| self.reader_optimized()) {
            let line: String = line.chars().take(500).collect();
            let (row, column) = (at.line + 1, at.character + 1);
            self.speak(&format!("Line {row}, column {column}: {line}"), cx);
        }
    }

    /// Called before each frame.
    pub(super) fn sync_reading(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.reading.asked = w.is_a11y_active();
        let parts = &self.parts;
        let parts = [&parts.primary, &parts.secondary, &parts.panel];
        self.reading.part = parts.iter().any(|part| part.is_focused(w));
        self.sync_fading(w, cx);
        let (row, comment) = match self.reader_optimized() {
            true => (self.chosen_row(w, cx), self.chosen_comment()),
            false => (None, None),
        };
        // Not again after some other list was open.
        if self.reading.comment != comment {
            self.reading.comment = comment;
            if let Some(words) = comment.and_then(|comment| self.comment_words(comment)) {
                self.announce(words, cx);
            }
        }
        if self.reading.row != row {
            self.reading.row.clone_from(&row);
            if let Some(row) = row {
                self.announce(row, cx);
            }
        }
        self.say_changes(w, cx);
    }

    /// The keyboard stays in the text while a row of these lists is chosen.
    fn chosen_row(&self, w: &Window, cx: &App) -> Option<String> {
        if let Some(picker) = &self.picker {
            let choice = self.choices.get(self.selected)?;
            let checked = match picker.checked() {
                Some(checked) if checked.contains(&choice.index) => "checked",
                Some(_) => "not checked",
                None => "",
            };
            let more = match picker {
                Picker::Extension {
                    items: Some(items), ..
                } => (items.iter().find(|item| item.handle == choice.index))
                    .and_then(|item| item.detail.as_deref()),
                _ => None,
            };
            let parts = [
                &*choice.title,
                &*choice.detail,
                more.unwrap_or_default(),
                &*choice.keys,
                checked,
            ];
            return Some(row_words(&parts, self.selected, self.choices.len()));
        }
        if let Some(review) = &self.search.review {
            let row = self.replacement_words(review, review.rows[review.cursor]);
            return Some(row_words(&[&row], review.cursor, review.rows.len()));
        }
        let Some(menu) = self.completion.menu() else {
            let Some(terminal) = self.focused_terminal(w, cx) else {
                let below = self.console_choice().or_else(|| self.address_choice(w, cx));
                return below.or_else(|| self.compared_line(w, cx));
            };
            let (row, index, count) = terminal.read(cx).spoken_suggestion()?;
            return Some(row_words(&[&row], index, count));
        };
        let index = menu.selected?;
        let item = &self.completion.focused()?.data;
        let note = item.note.as_deref().unwrap_or_default();
        let detail = item.detail.as_deref().unwrap_or_default();
        let parts = [
            &*item.label,
            note,
            view::suggestions::kind_words(item.kind),
            detail,
        ];
        Some(row_words(&parts, index, self.completion.rows()))
    }

    /// What the field of the console suggests.
    fn console_choice(&self) -> Option<String> {
        let menu = self.repl.menu.as_ref()?;
        let item = menu.items.get(menu.selected)?;
        let parts = [&*item.label, &*item.detail];
        Some(row_words(&parts, menu.selected, menu.items.len()))
    }

    /// The line at the cursor of a comparison, which isn't an editor.
    fn compared_line(&self, w: &Window, cx: &App) -> Option<String> {
        match self.tabs.get(self.active) {
            Some(Tab::Diff(diff, _)) if self.focus.is_focused(w) => diff.spoken_line(cx),
            _ => None,
        }
    }

    pub(super) fn announce_cursor(&mut self, w: &Window, cx: &mut Context<Self>) {
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        let Some(editor) = editor.filter(|editor| editor.focus_handle(cx).is_focused(w)) else {
            return;
        };
        let state = editor.read(cx);
        let at = Pos::at(state.text(), state.cursor());
        let place = format!("Line {}, Column {}", at.line + 1, at.character + 1);
        self.announce(place, cx);
    }

    /// The program has stopped, and a watched expression has this value.
    pub(super) fn watched(&mut self, item: &host::debug::Variable, cx: &mut Context<Self>) {
        let is_new = self.reading.has_changed(item);
        if is_new && self.settings.get(WATCHED, "") != false {
            self.announce(format!("{} = {}", item.name, item.value), cx);
        }
    }

    /// The state of the file belongs to the title for a screen reader.
    pub(super) fn title_for_reader(&self, template: &str) -> Option<String> {
        const STATE: &str = "${activeEditorState}";
        let wanted = self.reader_optimized()
            && self.settings.get(TITLE, "") != false
            && !template.contains(STATE);
        wanted.then(|| format!("{template}${{separator}}{STATE}"))
    }

    fn sync_fading(&mut self, w: &Window, cx: &mut Context<Self>) {
        let fades = self.settings.get(DIM, "") == true;
        self.reading.faded = fades.then(|| opacity(self.settings.get(OPACITY, "")));
        if fades {
            let parts = &self.parts;
            let others = [
                &parts.primary,
                &parts.secondary,
                &parts.panel,
                &self.status_items_of(w).focus,
                &parts.activity.focus,
            ];
            self.reading.beside = self.picker.is_some()
                || self.accessible.is_open()
                || self.menu_bar.active()
                || view::popup_menu::is_open(w, cx)
                || others.iter().any(|part| part.contains_focused(w, cx));
            let terminal = self.focused_terminal(w, cx);
            self.reading.terminal = terminal.map(Entity::entity_id);
            // What is in a part is only known after the frame that shows it.
            let focus = w.focused(cx).map(|focus| focus.downgrade());
            if self.reading.focus != focus {
                self.reading.focus = focus;
                let app = cx.entity();
                cx.defer(move |cx| app.update(cx, |_, cx| cx.notify()));
            }
        }
    }

    /// How much is left of the editor in a group. Web pages stay as they are.
    pub(super) fn editor_opacity(&self, group: usize, tab: &Tab) -> Option<f32> {
        let here = !self.reading.beside && self.groups.focused() == group;
        let page = matches!(
            tab,
            Tab::Custom(_) | Tab::Web(_) | Tab::Browser(_) | Tab::Extension(_)
        );
        self.reading.faded.filter(|_| !here && !page)
    }

    pub(super) fn terminal_opacity(&self, terminal: EntityId) -> Option<f32> {
        let here = self.reading.terminal == Some(terminal);
        self.reading.faded.filter(|_| !here)
    }
}

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    let row = |key: &str, title: &str, help: &str, default: Value| Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "native".into(),
        scope: "window".into(),
        choices: match default.as_bool() {
            Some(on) => vec![json!(on), json!(!on)],
            None => vec![],
        },
        default,
        ..Default::default()
    };
    [
        row(
            DIM,
            "Accessibility · Dim Unfocused Editors and Terminals",
            "Let editors and terminals fade while something else has the keyboard, so that it is clear where typing goes.",
            json!(false),
        ),
        Preference {
            kind: "number".into(),
            minimum: Some(0.2),
            maximum: Some(1.),
            ..row(
                OPACITY,
                "Accessibility · Dim Unfocused · Opacity",
                "How much is left of them, from 0.2 to 1.",
                json!(0.75),
            )
        },
        row(
            LINKS,
            "Accessibility · Underline Links",
            "Links have a line all the time, not only below the pointer.",
            json!(false),
        ),
        row(
            TITLE,
            "Accessibility · Window Title for Screen Readers",
            "While the window serves a screen reader, its title ends with the state of the file, such as Modified.",
            json!(true),
        ),
        row(
            WATCHED,
            "Accessibility · Announce Watched Variables",
            "Let a screen reader say the values of watched expressions when they change.",
            json!(true),
        ),
        Preference {
            kind: "string".into(),
            scope: "language-overridable".into(),
            ..row(
                LABEL,
                "Editor · Name for Screen Readers",
                "What a screen reader calls every editor. Without it an editor has the name of its file.",
                json!(""),
            )
        },
    ]
    .into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_faded_view_stays_readable() {
        for (value, left) in [
            (json!(0.5), 0.5),
            (json!(0), 0.2),
            (json!(7), 1.),
            (json!("x"), 0.75),
            (Value::Null, 0.75),
        ] {
            assert_eq!(opacity(&value), left);
        }
    }

    #[test]
    fn a_watched_value_is_new_once() {
        let mut state = State::default();
        let mut comes = |name: &str, value: &str| {
            state.has_changed(&host::debug::Variable {
                name: name.into(),
                value: value.into(),
                ..Default::default()
            })
        };
        assert!(comes("a", "1"));
        assert!(!comes("a", "1"));
        assert!(comes("b", "1"));
        assert!(comes("a", "2"));
        assert!(comes("a", "1"));
    }

    #[test]
    fn a_row_ends_with_its_place() {
        assert_eq!(
            row_words(&["Open", "", "Ctrl+O"], 1, 9),
            "Open, Ctrl+O, 2 of 9"
        );
    }

    #[test]
    fn rows_accept_their_own_defaults() {
        for row in preferences() {
            let listed = row.choices.is_empty() || row.choices.contains(&row.default);
            assert!(listed, "{}", row.key);
        }
    }
}
