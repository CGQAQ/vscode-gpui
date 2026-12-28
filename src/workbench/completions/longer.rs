//! Grey text of an extension that goes on after the selected suggestion. The
//! list keeps its keys. Once the suggestion is accepted, the extension can
//! suggest the rest by itself.
use super::{follow::Seen, ghost::tail, *};
use host::{Completion, InlineCompletion};

pub(super) struct Longer {
    /// The selected suggestion.
    id: u64,
    seen: Seen,
    /// What is in front of the cursor.
    leading: String,
    /// The question, until nothing comes of it.
    session: Option<u64>,
    /// What comes behind the cursor, the suggestion included.
    text: Option<String>,
    _delay: Task<()>,
}

/// The row that such a text starts with, or the one with most of it.
fn row_of(model: &Model, leading: &str, line: &str) -> Option<usize> {
    let text = line.strip_prefix(leading)?;
    let fits = (0..model.rows.len()).filter_map(|ix| {
        let rest = tail(&model.row(ix)?.data, leading)?;
        (!rest.is_empty() && text.starts_with(rest)).then_some((ix, rest.len()))
    });
    let longest = fits.reduce(|best, one| if one.1 > best.1 { one } else { best });
    longest.map(|(ix, _)| ix)
}

impl Completions {
    /// The grey text for a suggestion of the list.
    pub(super) fn longer(&self, item: &Completion) -> Option<&str> {
        let longer = self.longer.as_ref().filter(|longer| longer.id == item.id)?;
        longer.text.as_deref()
    }
}

impl Workbench {
    /// Extensions have something new, or none is left that could.
    pub(in crate::workbench) fn renew_longer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.completion.menu().is_some() {
            self.drop_longer();
            self.ask_longer(window, cx);
            self.refresh_ghost(window, cx);
        }
    }

    /// Asks for text that goes on after the selected suggestion.
    pub(super) fn ask_longer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.longer_question(window, cx);
        if let (Some(longer), Some((new, _))) = (&self.completion.longer, &wanted)
            && longer.id == new.0
            && longer.seen == new.1
        {
            return;
        }
        self.drop_longer();
        let Some(((id, seen, leading), question)) = wanted else {
            return;
        };
        // Whoever goes through the list does not stop at each suggestion.
        let delay = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let _ = this.update(cx, |app, _| app.send_longer(id, question));
        });
        self.completion.longer = Some(Longer {
            id,
            seen,
            leading,
            session: None,
            text: None,
            _delay: delay,
        });
    }

    /// The question, if grey text can come after the suggestion.
    fn longer_question(&self, window: &Window, cx: &App) -> Option<((u64, Seen, String), Value)> {
        let open = |menu: &&Menu| menu.state == State::Open && !menu.choice;
        self.completion.menu().filter(open)?;
        let doc = self.suggestion_editor(window, cx)?;
        let beside = self.stays_beside_list(doc, self.completion.model()?.incomplete);
        if beside
            || !self.inline.asks()
            || self.snoozes_inline()
            || !self.inline_in_snippet(doc)
            || !Self::ends_line(doc, cx)
            || doc.editor.read(cx).selections().len() != 1
        {
            return None;
        }
        let item = &self.completion.focused()?.data;
        let leading = self.typing_place(doc, cx).leading;
        tail(item, &leading)?;
        let seen = Seen::new(doc, cx);
        let question = json!({"type":"inlineCompletions","path":doc.key()?,"version":seen.version,
            "position":seen.selection.1,"automatic":true,
            "selected":{"start":item.start,"text":item.text()}});
        Some(((item.id, seen, leading), question))
    }

    fn send_longer(&mut self, id: u64, mut question: Value) {
        let session = self.inline.number();
        let Some(longer) = (self.completion.longer.as_mut()).filter(|longer| longer.id == id)
        else {
            return;
        };
        longer.session = Some(session);
        question["session"] = session.into();
        self.send(question);
    }

    /// Takes the answer to that question. Tells whether it was one.
    pub(in crate::workbench) fn longer_results(
        &mut self,
        session: u64,
        items: &[InlineCompletion],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let asked = |longer: &&Longer| longer.session == Some(session);
        let Some(longer) = self.completion.longer.as_ref().filter(asked) else {
            return false;
        };
        let same = |doc: &&Document| Seen::new(doc, cx) == longer.seen;
        let found = (self.suggestion_editor(window, cx).filter(same)).and_then(|_| {
            let item = self.completion.focused()?;
            let rest = tail(&item.data, &longer.leading).filter(|_| item.data.id == longer.id)?;
            let goes_on =
                |one: &InlineCompletion| one.text.len() > rest.len() && one.text.starts_with(rest);
            items.iter().position(goes_on)
        });
        if let Some(index) = found {
            let text = items[index].text.clone();
            if let Some(longer) = &mut self.completion.longer {
                longer.text = Some(text);
            }
            self.send(json!({"type":"shownInlineCompletion","session":session,"index":index}));
            self.refresh_ghost(window, cx);
            return true;
        }
        if let Some(longer) = &mut self.completion.longer {
            longer.session = None;
        }
        if !items.is_empty() {
            self.dismiss_longer(session, None);
        }
        true
    }

    fn dismiss_longer(&self, session: u64, taken: Option<usize>) {
        self.send(json!({"type":"dismissInlineCompletions","session":session,
            "rejected":false,"taken":taken}));
    }

    pub(super) fn drop_longer(&mut self) {
        let longer = self.completion.longer.take();
        if let Some(session) = longer.and_then(|longer| longer.session) {
            self.dismiss_longer(session, None);
        }
    }

    /// The suggestion was accepted, and so was a part of the text.
    pub(super) fn accept_longer(&mut self, item: &Completion) {
        let this = |longer: &mut Longer| longer.id == item.id && longer.text.is_some();
        let Some(longer) = self.completion.longer.take_if(this) else {
            return;
        };
        if let Some(session) = longer.session {
            let taken = tail(item, &longer.leading).map(|rest| rest.encode_utf16().count());
            self.dismiss_longer(session, taken);
        }
    }

    /// The row that goes with the grey text that is there when a list comes.
    pub(super) fn row_of_grey(&self, model: &Model, doc: &Document, cx: &App) -> Option<usize> {
        let leading = self.typing_place(doc, cx).leading;
        let line = self.grey_line(doc, cx);
        row_of(
            model,
            &leading,
            line.as_ref().or(self.completion.covered.as_ref())?,
        )
    }

    /// The line up to the cursor with the grey text of an extension.
    pub(super) fn grey_line(&self, doc: &Document, cx: &App) -> Option<String> {
        if let Some(longer) = &self.completion.longer {
            return Some(longer.leading.clone() + longer.text.as_ref()?);
        }
        let editor = &doc.editor;
        let text = (self.inline).preview(editor.entity_id(), editor.read(cx).cursor())?;
        Some(self.typing_place(doc, cx).leading + text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_starts_with_the_suggestion_of_the_grey_text() {
        let item = |id, label: &str| Completion {
            start: 2,
            asked: 2,
            ..Completion::choice(id, label)
        };
        let labels = ["con", "console", "const", "Console"];
        let items = (0..).zip(labels).map(|(id, label)| item(id, label));
        let mut model = Model::new(items.collect(), Default::default());
        let mut find = |leading: &str, line: &str| {
            model.filter(leading);
            let row = row_of(&model, leading, line)?;
            Some(model.row(row)?.data.label.clone())
        };
        assert_eq!(find("a co", "a console.log()").as_deref(), Some("console"));
        // More was typed since.
        assert_eq!(find("a cons", "a const x").as_deref(), Some("const"));
        assert_eq!(find("a co", "a cow"), None);
        assert_eq!(find("a cox", "a console.log()"), None);
    }
}
