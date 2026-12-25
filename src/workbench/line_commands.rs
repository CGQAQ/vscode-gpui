//! Text transformations use immutable LF snapshots and UTF-8 byte offsets.
//! Map every selection through the edits before publishing one undo step.
use super::*;
use std::ops::Range;

type Ranges = Vec<(Range<usize>, bool)>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Up,
    Down,
    CopyUp,
    CopyDown,
    Duplicate,
    Delete,
    Join,
    Ascending,
    Descending,
    Reverse,
    Unique,
    Trim,
    Transpose,
    Left,
    Right,
    Upper,
    Lower,
    Title,
    Camel,
    Pascal,
    Snake,
    Kebab,
}
use Op::*;

impl Op {
    fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "editor.action.moveLinesUpAction" => Self::Up,
            "editor.action.moveLinesDownAction" => Self::Down,
            "editor.action.copyLinesUpAction" => Self::CopyUp,
            "editor.action.copyLinesDownAction" => Self::CopyDown,
            "editor.action.duplicateSelection" => Self::Duplicate,
            "editor.action.deleteLines" => Self::Delete,
            "editor.action.joinLines" => Self::Join,
            "editor.action.sortLinesAscending" => Self::Ascending,
            "editor.action.sortLinesDescending" => Self::Descending,
            "editor.action.reverseLines" => Self::Reverse,
            "editor.action.removeDuplicateLines" => Self::Unique,
            "editor.action.trimTrailingWhitespace" => Self::Trim,
            "editor.action.transpose" => Self::Transpose,
            "deleteAllLeft" => Self::Left,
            "deleteAllRight" => Self::Right,
            "editor.action.transformToUppercase" => Self::Upper,
            "editor.action.transformToLowercase" => Self::Lower,
            "editor.action.transformToTitlecase" => Self::Title,
            "editor.action.transformToCamelcase" => Self::Camel,
            "editor.action.transformToPascalcase" => Self::Pascal,
            "editor.action.transformToSnakecase" => Self::Snake,
            "editor.action.transformToKebabcase" => Self::Kebab,
            _ => return None,
        })
    }
}
/// A new line follows the language's rules like Enter does. True is below.
fn inserts_line(id: &str) -> Option<bool> {
    match id {
        "editor.action.insertLineBefore" => Some(false),
        "editor.action.insertLineAfter" => Some(true),
        _ => None,
    }
}

pub(crate) fn is_command(id: &str) -> bool {
    Op::parse(id).is_some()
        || inserts_line(id).is_some()
        || comments::Action::parse(id).is_some()
        || brackets::Action::parse(id).is_some()
}

pub(super) fn comment_syntax(language: &str) -> Option<&'static host::CommentSyntax> {
    comments::BUILTINS.get(language)
}

/// Put lines into comments or take them out, in a text that is no document.
pub(super) fn toggle_comment(
    app: &Workbench,
    about: (&str, Option<&Path>, usize),
    text: &str,
    selections: &Ranges,
) -> Option<(String, Ranges)> {
    comments::Action::Toggle.apply_in(app, about, text, selections)
}

#[derive(Default)]
pub(super) struct Options {
    pub auto_save: bool,
    pub exclude_brackets: bool,
}

pub(super) mod brackets;
pub(super) mod trees;
pub(super) use brackets::valid as valid_brackets;
mod case;
mod comments;
pub(super) mod convert;
mod edits;
mod lines;
#[cfg(test)]
mod tests;

impl Workbench {
    pub(super) fn line_command(
        &mut self,
        id: &str,
        options: Options,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let bracket = brackets::Action::parse(id);
        let navigation = bracket.is_some_and(|action| action != brackets::Action::Remove);
        let tab = self.tabs.get(self.active);
        let tab = tab.filter(|tab| navigation || tab.is_writable());
        let Some(doc) = tab.and_then(Tab::text) else {
            return false;
        };
        let (editor, text) = (doc.editor.clone(), doc.text.clone());
        let state = editor.read(cx);
        if (!navigation && !state.is_editable()) || state.is_composing() || state.value() != text {
            return false;
        }
        let selections = state.selections();
        if let Some(below) = inserts_line(id) {
            let Some(change) = self.insert_line_change(&editor, &text, &selections, below) else {
                return false;
            };
            self.indent(&editor, change, w, cx);
            w.focus(&editor.focus_handle(cx), cx);
            self.publish_command(true, w, cx);
            return true;
        }
        let result = if let Some(op) = Op::parse(id) {
            let separators = tab.and_then(Tab::placed_text).and_then(|(doc, path)| {
                let settings = &self.settings;
                settings
                    .at(path, "editor.wordSeparators", doc.language())
                    .as_str()
            });
            let options = lines::Options {
                auto_save: options.auto_save,
                separators: separators.unwrap_or(cursor_motion::words::DEFAULT_SEPARATORS),
            };
            let moved = lines::transform(&text, &selections, op, &options);
            match (moved, op) {
                (Some((next, ranges)), Up | Down) if next != text.as_ref() => {
                    self.moved_change(&editor, next, ranges, op == Down)
                }
                (moved, _) => moved,
            }
        } else if let Some(action) = bracket {
            action.apply(self, &text, &selections, options.exclude_brackets)
        } else {
            comments::Action::parse(id).and_then(|action| action.apply(self, &text, &selections))
        };
        let Some((next, ranges)) = result else {
            return false;
        };
        let changed = next != text.as_ref();
        let (next, ranges) = match changed {
            true => auto_indent::blank::join_text(&editor, &text, next, ranges, cx),
            false => (next, ranges),
        };
        if changed {
            let edits = document::Tracked::between(&text, &next);
            let keep = tracked::Keep::Reveal;
            self.edit_text(&editor, &edits, &next, ranges.clone(), keep, w, cx);
        }
        editor.update(cx, |state, cx| {
            if navigation && let Some((primary, _)) = ranges.first() {
                for offset in [primary.start, primary.end] {
                    let pos = Pos::at(state.text(), offset);
                    state.unfold_at(
                        lsp_types::Position::new(pos.line as u32, pos.character as u32),
                        cx,
                    );
                }
            }
            state.set_selections(ranges, cx);
        });
        w.focus(&editor.focus_handle(cx), cx);
        self.publish_command(changed, w, cx);
        true
    }

    /// Extensions may read the new text and selections the instant a command
    /// they started returns, so publish both before replying.
    pub(super) fn publish_command(
        &mut self,
        changed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if changed {
            if self.tabs[self.active].text().is_some() {
                self.changed(self.active, w, cx);
            }
            return cx.notify();
        }
        let tab = &mut self.tabs[self.active];
        match tab {
            Tab::Doc(_) | Tab::Search(_) => {
                if let Some(doc) = tab.text_mut()
                    && doc.capture_selections(cx)
                    && doc.key().is_some()
                    && let Some(host) = &self.host
                {
                    host.send(doc.selection_event("command"));
                }
            }
            Tab::Virtual(_) => self.virtual_selection(self.active, cx),
            Tab::Notebook(_) => self.send_selection(self.active),
            _ => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
fn caret(at: usize) -> (Range<usize>, bool) {
    (at..at, false)
}
