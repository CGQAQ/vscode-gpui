//! Inlay hints in the sides of a comparison that nobody can type in. They
//! stand between the letters like the texts of extensions.
use super::{extras::Note, *};
use crate::{
    document::Document,
    workbench::{
        Tab,
        decorations::{
            hints::{Key, Style},
            look::Content,
        },
    },
};
use gpui::{EntityId, Window};
use gpui_kit::component::input::{Rope, RopeExt};
use lsp_types::{InlayHint, InlayHintKind};

/// How many lines more than those on the screen are asked for at once.
const MORE: usize = 100;

/// The hint of an extension at a byte, and whether it follows the cursor there.
type Placed = (usize, bool, Arc<Content>);

/// What extensions said about a side.
#[derive(Default)]
pub(super) struct Hints {
    /// The question, which has another number when all answers are old.
    asked: Option<(usize, String, Range<usize>)>,
    all: Vec<InlayHint>,
    style: Style,
    placed: Rc<[Placed]>,
}

/// The parts of the hints in the order of their places.
fn placed(hints: &[InlayHint], style: &Style, text: &Rope) -> Rc<[Placed]> {
    let mut placed = Vec::new();
    for hint in hints {
        let line = hint.position.line as usize;
        if line >= text.lines_len() {
            continue;
        }
        let place = Pos {
            line,
            character: hint.position.character as usize,
        };
        let after = hint.kind != Some(InlayHintKind::PARAMETER);
        let parts = style.parts(hint).unwrap_or_default().into_iter();
        placed.extend(parts.map(|part| (place.byte(text), after, part)));
    }
    placed.sort_by_key(|(at, after, _)| (*at, *after));
    placed.into()
}

/// The hints in a line, with places from its start. One of them can look like a
/// link.
pub(super) fn in_line(
    all: &[Placed],
    line: &Range<usize>,
    lit: Option<(Key, bool)>,
) -> impl Iterator<Item = Note> {
    let first = all.partition_point(|(at, ..)| *at < line.start);
    let here = all[first..].iter();
    let here = here.take_while(|(at, ..)| *at <= line.end);
    here.map(move |(at, after, content)| Note {
        at: at - line.start,
        after: *after,
        content: match lit {
            Some((key, follows)) if content.hint == Some(key) => Arc::new(content.linked(follows)),
            _ => content.clone(),
        },
    })
}

impl DiffEditor {
    pub(super) fn hints(&self, side: Side) -> Rc<[Placed]> {
        self.state.hints[side.index()].borrow().placed.clone()
    }

    /// The part of a hint under the mouse in the side of this editor.
    pub(in crate::workbench) fn hint_under(
        &self,
        editor: EntityId,
        mouse: Point<Pixels>,
    ) -> Option<Key> {
        let mut texts = self.texts();
        let index = texts.position(|doc| doc.editor.entity_id() == editor)?;
        self.state.hint_at(Side::BOTH[index], mouse)
    }

    /// The lines of a side on the screen.
    fn lines_shown(&self, side: Side) -> Option<Range<usize>> {
        // One column has a part of the original text at most.
        if side == Side::Old && self.state.layout() != Layout::Split {
            return None;
        }
        let mut sides = self.editors();
        let shown = sides.find(|editor| editor.is_new == (side == Side::New));
        let shown = shown?.shown?;
        Some(shown.start.line..shown.end.line + 1)
    }
}

impl Workbench {
    /// Whether extensions have something for the texts in lists.
    pub(in crate::workbench) fn asks_about_lists(&self) -> bool {
        self.layers.inlays.enabled || self.offers_lenses() || self.has_commenters()
    }

    fn hint_style(&self, doc: &Document, size: f32) -> Style {
        let path = doc.key().map(sides::subject);
        let get = |key: &str| self.settings.at(path, key, doc.language()).clone();
        Style::new(get, size)
    }

    /// Ask extensions about the hints of a side that is on the screen.
    pub(super) fn hint_side(&mut self, version: u64, side: Side, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let state = diff.state.clone();
        let hints = &state.hints[side.index()];
        let Some(doc) = diff.text(side) else { return };
        let shown = diff.lines_shown(side);
        let shown = shown.filter(|_| self.layers.inlays.enabled && doc.key().is_some());
        let Some(shown) = shown else {
            if !hints.borrow().placed.is_empty() {
                hints.take();
            }
            return;
        };
        let text = doc.editor.read(cx).text().clone();
        let style = self.hint_style(doc, state.options.get().size);
        if hints.borrow().style != style {
            let mut hints = hints.borrow_mut();
            hints.placed = placed(&hints.all, &style, &text);
            hints.style = style;
        }
        let round = self.layers.inlays.round;
        let is_known = |(last, language, lines): &(usize, String, Range<usize>)| {
            let has = lines.start <= shown.start && shown.end.min(text.lines_len()) <= lines.end;
            *last == round && *language == doc.language() && has
        };
        if hints.borrow().asked.as_ref().is_some_and(is_known) {
            return;
        }
        let lines = shown.start.saturating_sub(MORE)..(shown.end + MORE).min(text.lines_len());
        let Some(last) = lines.end.checked_sub(1) else {
            return;
        };
        let start = Pos {
            line: lines.start,
            character: 0,
        };
        let end = Pos::at(&text, text.line_end_offset(last));
        let asked = Some((round, doc.language().to_owned(), lines));
        let editor = doc.editor.entity_id();
        let answer = self.ask_layer(editor, |l| &mut l.inlays, Some((start, end)), false);
        hints.borrow_mut().asked = asked.clone();
        let Some(answer) = answer else { return };
        cx.spawn(async move |this, cx| {
            // Another question can take the place of this one.
            let Ok(all) = answer.recv().await else { return };
            let _ = this.update(cx, |_, cx| {
                let mut hints = state.hints[side.index()].borrow_mut();
                if hints.asked == asked {
                    hints.placed = placed(&all, &hints.style, &text);
                    hints.all = all;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Languages know the files of a list that are on the screen.
    pub(super) fn read_listed(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if !self.asks_about_lists() {
            return;
        }
        let Some(page) = self.multi_diff(id) else {
            return;
        };
        let known = |diff: &&DiffEditor| diff.known.iter().any(Option::is_some);
        let shown = page.shown_texts().map(|(_, diff, _)| diff).filter(known);
        for version in shown.map(|diff| diff.version).collect::<Vec<_>>() {
            self.make_compared_texts(version, w, cx);
            for side in Side::BOTH {
                self.hint_side(version, side, cx);
            }
        }
    }

    /// The hints that a side has now, for workflows.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn side_hints(&self, version: u64, is_new: bool) -> Vec<String> {
        let side = if is_new { Side::New } else { Side::Old };
        let hints = self.comparison(version).map(|diff| diff.hints(side));
        let hints = hints.iter().flat_map(|hints| hints.iter());
        hints
            .map(|(at, _, part)| format!("{at} {}", part.text.as_deref().unwrap_or_default()))
            .collect()
    }
}

impl Tab {
    /// The comparisons of this tab, which are several in a list.
    pub(in crate::workbench) fn comparisons(&self) -> impl Iterator<Item = &DiffEditor> {
        let (own, listed) = match self {
            Self::Diff(diff, _) => (Some(&**diff), None),
            Self::Changes(page) => (None, Some(page.comparisons())),
            _ => (None, None),
        };
        own.into_iter().chain(listed.into_iter().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hint(line: u32, character: u32, kind: u8, texts: &[&str]) -> InlayHint {
        let parts = texts.iter().enumerate().map(|(ix, text)| (ix, text.len()));
        let parts: Vec<_> = parts.collect();
        serde_json::from_value(json!({
            "position": {"line": line, "character": character}, "label": texts.concat(),
            "kind": kind, "data": {"session": 1, "index": 0, "parts": parts},
        }))
        .unwrap()
    }

    #[test]
    fn hints_are_at_their_letters_in_order() {
        let text = Rope::from("fn a\n🦀b(1, 2)\nend");
        let hints = [
            hint(1, 7, 2, &["y:"]),
            hint(1, 4, 2, &["x", ":"]),
            hint(0, 4, 1, &[" -> u8"]),
            hint(9, 0, 1, &["gone"]),
        ];
        let all = placed(&hints, &Style::default(), &text);
        let shown = |line: Range<usize>| -> Vec<_> {
            let notes = in_line(&all, &line, None);
            let text = |note: &Note| note.content.text.clone().unwrap().to_string();
            notes
                .map(|note| (note.at, note.after, text(&note)))
                .collect()
        };
        let said = |at, after, text: &str| (at, after, text.to_owned());
        assert_eq!(shown(0..4), [said(4, true, " -> u8")]);
        let second = [
            said(6, false, "x"),
            said(6, false, ":"),
            said(9, false, "y:"),
        ];
        assert_eq!(shown(5..16), second);
        assert!(shown(17..20).is_empty());
        // Both parts have the same key here, as each hint is the first one.
        let lit = in_line(&all, &(5..16), Some(((1, 0, 1), true)));
        let lines = lit.map(|note| note.content.skin.line.is_some());
        assert_eq!(lines.collect::<Vec<_>>(), [false, true, false]);
    }
}
