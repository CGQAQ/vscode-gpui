//! What the view shows for each part of the window.
use super::*;
use crate::host::{
    Problem,
    review_comments::{Comment, Thread},
};
use crate::workbench::{
    developer::tool::Kind,
    hovers::{Part as Piece, Says},
};

fn page(title: impl Into<String>, text: impl Into<String>) -> Page {
    let (text, code) = plain::code_lines(&text.into());
    Page {
        title: title.into(),
        text,
        code,
        at_end: false,
    }
}

fn problem(problem: &Problem) -> String {
    let level = match problems::filter::level(problem) {
        0 => "Error",
        1 => "Warning",
        _ => "Info",
    };
    let mut text = format!("{level}: {}", problem.message);
    if let Some(source) = &problem.source {
        text.push_str(&format!("\nSource: {source}"));
    }
    for place in &problem.related {
        text.push_str(&format!("\n- {}", place.message));
    }
    text
}

/// The text of a part of a hover. One that is still to come has none.
fn piece(piece: &Piece) -> Option<String> {
    match &piece.says {
        Says::Problem(found) => Some(problem(found)),
        Says::Texts { hover, .. } => {
            let texts = hover.contents.iter().map(|text| plain::plain(&text.value));
            Some(texts.collect::<Vec<_>>().join("\n\n"))
        }
        // A picker for colors has nothing to read: its color is in the text.
        Says::Color(_) | Says::Loading => None,
    }
}

fn comment(comment: &Comment) -> String {
    let mut text = comment.author.clone();
    for more in [&comment.label, &comment.timestamp].into_iter().flatten() {
        text.push_str(&format!(", {more}"));
    }
    text.push('\n');
    match comment.markdown {
        true => text.push_str(&plain::plain(&comment.body)),
        false => text.push_str(comment.body.trim_end()),
    }
    let given = comment.reactions.iter().filter(|item| item.count > 0);
    let given: Vec<_> = given
        .map(|item| format!("{} {}", item.label, item.count))
        .collect();
    if !given.is_empty() {
        text.push_str(&format!("\nReactions: {}", given.join(", ")));
    }
    text
}

impl Workbench {
    /// The conversation with the keyboard, or the open one at the cursor.
    fn read_thread(&self, w: &Window, cx: &App) -> Option<&Thread> {
        if let Some((controller, handle, _)) = self.comments.focused_input(w, cx) {
            return self.comments.thread((controller, handle));
        }
        let editor = self.tabs.get(self.active)?.editor()?;
        if !editor.focus_handle(cx).is_focused(w) {
            return None;
        }
        let state = editor.read(cx);
        let line = state.text().offset_to_point(state.cursor()).row;
        let thread = self.comments.thread(self.comments.focused?)?;
        let here = thread
            .range
            .is_some_and(|range| (range[0]..=range[2]).contains(&line));
        (here && thread.expanded && self.current_thread(thread)).then_some(thread)
    }

    /// The part of the window that has the keyboard.
    pub(super) fn accessible_topic(&self, w: &Window, cx: &App) -> Topic {
        let in_changes = self.changes.focus.is_focused(w)
            || self
                .message_context(w, cx)
                .iter()
                .any(|(name, yes)| *name == "scmRepository" && *yes);
        if self.accessible.shown.is_some() {
            return Topic::View;
        } else if let Some(term) = self.focused_terminal(w, cx) {
            return match term.focus_handle(cx).is_focused(w) {
                true => Topic::Terminal,
                false => Topic::TerminalFind,
            };
        } else if self.finds_in_page(w, cx) {
            return Topic::PageFind;
        } else if self.filters_problems(w, cx) {
            return Topic::ProblemFilter;
        } else if self.filters_output(w, cx) {
            return Topic::OutputFilter;
        } else if self.find_has_keys(w, cx) {
            return Topic::Find;
        } else if self.search.focused(w, cx) || self.found.focus.is_focused(w) {
            return Topic::Search;
        } else if self.comments.focused_input(w, cx).is_some() {
            return Topic::Comments;
        } else if self.console_focused(w, cx) {
            return Topic::Console;
        } else if self.debug.focused_view(w).is_some() {
            return Topic::Debug;
        } else if in_changes {
            return Topic::Changes;
        } else if self.focused_contents(w).is_some() {
            return Topic::Files;
        } else if self.own_help(w, cx).is_some() {
            return Topic::Own;
        } else if self.active_merge().is_some() {
            return Topic::Merge;
        }
        match self.front_tab() {
            Some(Tab::Diff(..)) => Topic::Diff,
            Some(Tab::Notebook(book)) if book.is_interactive() => Topic::Repl,
            Some(Tab::Notebook(_)) => Topic::Notebook,
            Some(Tab::Shortcuts(_)) => Topic::Shortcuts,
            Some(Tab::Tool(page))
                if page.kind == Kind::Welcome && self.guides.current().is_some() =>
            {
                Topic::Walkthrough
            }
            Some(Tab::Tool(page)) if page.kind == Kind::Notes => Topic::Notes,
            _ => Topic::Editor,
        }
    }

    pub(super) fn readable(&self, w: &Window, cx: &App) -> Option<Found> {
        let found = |topic, pages: Vec<Page>, page| Found { topic, pages, page };
        let pages = self.hover_pages();
        if !pages.is_empty() {
            return Some(found(Topic::Hover, pages, 0));
        }
        if let Some((lines, index)) = self.inline.offers(cx) {
            let name = Topic::Suggestion.name();
            let pages = lines.into_iter().map(|line| page(name, line)).collect();
            return Some(found(Topic::Suggestion, pages, index));
        }
        let pages = self.notice_pages();
        if self.notices.list.has_toasts() && !pages.is_empty() {
            return Some(found(Topic::Notification, pages, 0));
        }
        if let Some(thread) = self
            .read_thread(w, cx)
            .filter(|thread| !thread.comments.is_empty())
        {
            let selected = self.comments.selected;
            let at = |one: &Comment| Some(one.id) == selected;
            let at = thread.comments.iter().position(at).unwrap_or(0);
            let title = format!("Comment on line {}", thread.line() + 1);
            let pages = thread.comments.iter().map(|one| page(&title, comment(one)));
            return Some(found(Topic::Comments, pages.collect(), at));
        }
        let output = self.repl.visible_text(false);
        if self.console_focused(w, cx) && !output.is_empty() {
            let page = Page {
                at_end: true,
                ..page(Topic::Console.name(), output)
            };
            return Some(found(Topic::Console, vec![page], 0));
        }
        if self.accessible_topic(w, cx) == Topic::Diff
            && let Some(diff) = self.active_comparison()
        {
            let (texts, current) = diff.plain_texts();
            let pages = texts
                .into_iter()
                .map(|(place, text)| page(format!("Change at {place}"), text));
            let pages: Vec<_> = pages.collect();
            if !pages.is_empty() {
                return Some(found(Topic::Diff, pages, current));
            }
        }
        let topic = self.accessible_topic(w, cx);
        if matches!(topic, Topic::Notebook | Topic::Repl)
            && let Some(Tab::Notebook(book)) = self.tabs.get(self.active)
        {
            let (texts, current) = book.outputs();
            let pages = texts
                .into_iter()
                .map(|(cell, text)| page(format!("Output of cell {}", cell + 1), text));
            let pages: Vec<_> = pages.collect();
            if !pages.is_empty() {
                return Some(found(topic, pages, current));
            }
        }
        if topic == Topic::Walkthrough
            && let Some((texts, current)) = self.guide_texts(cx)
        {
            let pages = texts.into_iter().map(|(title, text)| page(title, text));
            return Some(found(topic, pages.collect(), current));
        }
        if topic == Topic::Notes
            && let Some(notes) = &self.updates.page
        {
            let title = format!("Release Notes: {}", notes.version);
            let text = plain::plain(&notes.source);
            return Some(found(topic, vec![page(title, text)], 0));
        }
        // Nothing here. Notifications that are gone can still be read.
        let pages = self.notice_pages();
        (!pages.is_empty()).then(|| found(Topic::Notification, pages, 0))
    }

    fn notice_pages(&self) -> Vec<Page> {
        let notices = self.notices.list.items().iter();
        let notices = notices.filter(|notice| notice.text.raw != NOTHING);
        let page = |notice: &notices::model::Notice| {
            let (level, text) = (notice.level.spoken(), &notice.text.shown);
            page(Topic::Notification.name(), format!("{level}: {text}"))
        };
        notices.map(page).collect()
    }

    fn hover_pages(&self) -> Vec<Page> {
        let card = self.hovers.card.as_ref();
        let texts = card
            .into_iter()
            .flat_map(|card| &card.parts)
            .filter_map(piece);
        let texts = texts.filter(|text| !text.is_empty());
        texts.map(|text| page(Topic::Hover.name(), text)).collect()
    }

    /// Ask the extension for more or less of the text that is read.
    pub(super) fn adjust_read_hover(&mut self, more: bool) {
        let Some(text) = self
            .accessible
            .text()
            .filter(|text| text.topic == Topic::Hover)
        else {
            return;
        };
        let card = self.hovers.card.as_ref();
        let parts = card.into_iter().flat_map(|card| &card.parts);
        let read = parts.filter(|part| piece(part).is_some_and(|text| !text.is_empty()));
        let Some(Says::Texts { hover, .. }) = read.map(|part| &part.says).nth(text.page) else {
            return;
        };
        let can = if more { hover.more } else { hover.less };
        if let Some(key) = hover.key.filter(|_| can) {
            self.adjust_hover(key, more);
        }
    }

    /// Show what the extension has changed in the hover.
    pub(super) fn sync_read_hover(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let shown = self.accessible.shown.as_ref();
        if shown.is_none_or(|shown| shown.topic != Topic::Hover) {
            return;
        }
        let pages = self.hover_pages();
        // The hover itself can be gone by now.
        if let Some(shown) = &mut self.accessible.shown
            && !pages.is_empty()
            && shown.pages != pages
        {
            let last = shown.page().text.clone();
            shown.page = shown.page.min(pages.len() - 1);
            shown.pages = pages;
            if shown.page().text != last {
                self.show_page(w, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_begins_with_its_author() {
        let one: Comment = serde_json::from_value(json!({
            "id": 1, "author": "Ada", "body": "Use **two** lines.", "markdown": true,
            "label": "Pending", "timestamp": "yesterday", "editing": false,
            "actions": [], "editActions": [], "reactions": [
                {"label": "👍", "count": 2, "active": false, "enabled": true},
                {"label": "🎉", "count": 0, "active": false, "enabled": true},
            ]
        }))
        .unwrap();
        let expected = "Ada, Pending, yesterday\nUse two lines.\nReactions: 👍 2";
        assert_eq!(comment(&one), expected);
    }

    #[test]
    fn a_problem_begins_with_how_bad_it_is() {
        let one: Problem = serde_json::from_value(json!({
            "path": "a.rs", "line": 0, "character": 0, "endLine": 0, "endCharacter": 1,
            "severity": "warn", "message": "unused", "source": "rustc"
        }))
        .unwrap();
        assert_eq!(problem(&one), "Warning: unused\nSource: rustc");
    }
}
