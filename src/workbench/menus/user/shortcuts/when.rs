//! The field for the condition of a shortcut, in its row.
use super::*;
use crate::workbench::locale::Hint;
use crate::workbench::{
    locale::Input,
    offers::{Offers, Press},
};
use gpui::{IntoElement, div, px};

pub(super) struct When {
    pub input: Entity<InputState>,
    /// Everything that a condition can ask for.
    names: Vec<String>,
    pub offers: Option<Offers>,
    _subscriptions: [Subscription; 2],
}

/// The name around the cursor, and what is typed of it.
fn word(text: &str, cursor: usize) -> Option<(std::ops::Range<usize>, &str)> {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | ':');
    let (before, after) = (text.get(..cursor)?, &text[cursor..]);
    let start = before.trim_end_matches(part).len();
    let end = cursor + after.len() - after.trim_start_matches(part).len();
    Some((start..end, &before[start..]))
}

impl When {
    fn new(text: &str, names: Vec<String>, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| {
            let mut input = InputState::new(w, cx).hint("Type when context", w, cx);
            input.set_value(text.to_owned(), w, cx);
            input.select_all(w, cx);
            input
        });
        let typed = cx.subscribe(&input, |app, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                app.offer_names(false, cx);
            }
        });
        let focus = input.focus_handle(cx);
        let left = cx.on_blur(&focus, w, |app, _, cx| {
            app.leave_mode(|mode| matches!(mode, Mode::When(_)), cx);
        });
        w.focus(&focus, cx);
        Self {
            input,
            names,
            offers: None,
            _subscriptions: [typed, left],
        }
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    fn take(&mut self, row: Option<usize>, w: &mut Window, cx: &mut Context<Workbench>) {
        if let Some(offers) = self.offers.take() {
            offers.insert(row, &self.input, w, cx);
            cx.notify();
        }
    }

    pub fn view(&self, cx: &mut Context<Workbench>) -> impl IntoElement + use<> {
        let p = theme::palette(cx);
        let app = cx.weak_entity();
        let take = move |row, w: &mut Window, cx: &mut App| {
            let _ = app.update(cx, |app, cx| {
                if let Some(when) = app.shortcut_page().and_then(Page::when) {
                    when.take(Some(row), w, cx);
                }
            });
        };
        let offers = self.offers.as_ref();
        let offers = offers.map(|offers| offers.view("condition-names", 32., take, cx));
        let field = Input::new(&self.input)
            .field(p)
            .aria_label("Type when context. Press Enter to confirm or Escape to cancel.");
        div()
            .relative()
            .w_full()
            .pr(px(8.))
            .child(field)
            .children(offers)
    }
}

impl Page {
    pub(super) fn when(&mut self) -> Option<&mut When> {
        match &mut self.mode {
            Mode::When(when) => Some(when),
            _ => None,
        }
    }

    pub(super) fn has_when(&self, w: &Window, cx: &App) -> bool {
        matches!(&self.mode, Mode::When(when) if when.input.focus_handle(cx).is_focused(w))
    }

    pub(super) fn has_offers(&self) -> bool {
        matches!(&self.mode, Mode::When(when) if when.offers.is_some())
    }
}

impl Workbench {
    pub(super) fn edit_condition(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let names = Keys::new(self, self.binding_focus(w, cx), w, cx);
        let names = names.all().into_keys().map(String::from).collect();
        let page = self.shortcut_page().context("Missing shortcuts")?;
        let row = page.target().context("Select a command first.")?;
        ensure!(!row.strokes.is_empty(), "This command has no shortcut.");
        ensure!(!row.removed, "Restore this binding before changing it.");
        ensure!(
            page.profile.is_some(),
            "Correct keybindings.json and refresh first."
        );
        let when = When::new(&row.when.clone(), names, w, cx);
        page.notice.clear();
        page.mode = Mode::When(Box::new(when));
        page.scroll
            .scroll_to_item(page.selected, ScrollStrategy::Nearest);
        Ok(())
    }

    /// Without letters there are only names if someone asks for them.
    fn offer_names(&mut self, asked: bool, cx: &mut Context<Self>) {
        let Some(when) = self.shortcut_page().and_then(Page::when) else {
            return;
        };
        let input = when.input.read(cx);
        let text = input.value();
        let names = when.names.iter().map(String::as_str);
        let is_done = |typed: &str| typed.is_empty() || when.names.iter().any(|name| name == typed);
        when.offers = word(&text, input.cursor())
            .filter(|(_, typed)| asked || !is_done(typed))
            .and_then(|(word, typed)| Offers::new(names, typed, word));
        cx.notify();
    }

    /// Keys of the field, which has the keyboard.
    pub(super) fn condition_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.key == "space" && key.modifiers == gpui::Modifiers::control() {
            self.offer_names(true, cx);
            return true;
        }
        let Some(when) = self.shortcut_page().and_then(Page::when) else {
            return false;
        };
        match when.offers.as_mut().and_then(|offers| offers.press(key)) {
            Some(Press::Take) => when.take(None, w, cx),
            Some(Press::Close) => when.offers = None,
            Some(Press::Moved) => {}
            None => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_around_the_cursor_has_dots_and_colons() {
        let text = "a && !view.x:y == 1";
        assert_eq!(word(text, 10), Some((6..14, "view")));
        assert_eq!(word(text, 1), Some((0..1, "a")));
        assert_eq!(word(text, 5), Some((5..5, "")));
        assert_eq!(word("ü", 1), None);
    }
}
