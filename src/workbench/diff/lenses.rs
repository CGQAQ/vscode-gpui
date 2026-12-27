//! Code lenses in a comparison. A line with some has them in a row of their
//! own, and the other side has nothing in this row.
use super::{lines::Lines, *};
use crate::{
    document::Document,
    workbench::{
        Tab,
        lenses::{LensRows, lens_row},
    },
};
use gpui::{AnyElement, App, Font};

/// The lines of both sides that have code lenses above them.
pub(super) type LensLines = [Option<Rc<[usize]>>; 2];

/// What the sides have for this frame.
#[derive(Clone, Default)]
pub(super) struct Lenses {
    sides: [Option<(u64, Rc<LensRows>)>; 2],
    lines: LensLines,
    /// The modified text has an editor, which shows them itself.
    live: Option<Side>,
    font: Option<Font>,
    size: f32,
}

impl Lenses {
    pub fn lines(&self) -> LensLines {
        self.lines.clone()
    }

    /// What a newer comparison of the texts has until there is an answer.
    pub fn kept(&self) -> Self {
        Self {
            lines: self.lines(),
            ..Default::default()
        }
    }
}

impl DiffEditor {
    pub(super) fn lenses(&self, app: Option<&Workbench>, cx: &App) -> Lenses {
        let Some(app) = app else {
            return Lenses::default();
        };
        let options = self.state.options.get();
        if !options.lenses {
            return Lenses::default();
        }
        let docs = Side::BOTH.map(|side| app.side_doc(self, side));
        let sides = docs.map(|doc| app.lenses_of(doc?));
        let [old, new] = self.state.lenses.borrow().lines();
        // Nobody asks for those of the original in one column.
        let old = old.filter(|_| self.state.layout() == Layout::Split);
        let lines = [
            app.compared_lens_lines(docs[0], old),
            app.compared_lens_lines(docs[1], new),
        ];
        let path = docs[1].and_then(Document::key).map(sides::subject);
        let language = docs[1].map_or("plaintext", Document::language);
        let (font, size) = (app.settings).lens_font(path, language, options.size, cx);
        // They have one row, which is as high as the others.
        let size = size.min((options.tall / 1.1).floor());
        Lenses {
            sides,
            lines,
            live: self.typed_side(),
            font,
            size,
        }
    }
}

impl Workbench {
    /// The texts of visible comparisons that ask for code lenses.
    pub(in crate::workbench) fn compared_with_lenses(&self) -> impl Iterator<Item = &Document> {
        let tabs = (0..self.groups.len()).filter_map(|group| self.groups.selected(group));
        let diffs = tabs.flat_map(|ix| {
            let (own, listed) = match self.tabs.get(ix) {
                Some(Tab::Diff(diff, _)) => (Some(&**diff), None),
                Some(Tab::Changes(page)) => (None, Some(page.shown_texts())),
                _ => (None, None),
            };
            let listed = listed.into_iter().flatten().map(|(_, diff, _)| diff);
            own.into_iter().chain(listed)
        });
        let diffs = diffs.filter(|diff| diff.state.options.get().lenses);
        // One column has the lines of the modified text only.
        diffs.flat_map(|diff| {
            let old = self.side_doc(diff, Side::Old);
            let old = old.filter(|_| diff.state.layout() == Layout::Split);
            old.into_iter().chain(self.modified_doc(diff))
        })
    }
}

impl Lines {
    pub(super) fn lens_row(&self, lines: [Option<usize>; 2]) -> AnyElement {
        let Self { model, style, .. } = self;
        let widths = style.text_widths(self.state.width.get());
        let sides = Side::BOTH.map(|side| {
            let line = lines[side.index()]?;
            let shown = self.lenses.sides[side.index()].as_ref();
            let shown = shown.filter(|_| self.lenses.live != Some(side));
            let Some((id, actions)) = shown.and_then(|(id, rows)| Some((id, rows.get(&line)?)))
            else {
                return Some(div());
            };
            let source = match side {
                Side::Old => &model.old,
                Side::New => &model.new,
            };
            let text = source.display(line, false);
            let indent = &text[..text.len() - text.trim_start().len()];
            let width = widths[side.index()];
            let row = lens_row(&self.owner, *id, actions, width, style.colors)
                .text_size(px(self.lenses.size))
                .when_some(self.lenses.font.clone(), |row, font| row.font(font));
            Some(div().flex().child(indent.to_owned()).child(row))
        });
        style.beside(sides).into_any_element()
    }
}

impl Style {
    /// A row between the lines with something on one side or on both.
    fn beside(&self, sides: [Option<Div>; 2]) -> Div {
        let pane = |content: Option<Div>, gutter: Pixels| {
            let pane = div().flex().flex_1().min_w_0().h_full().overflow_hidden();
            let Some(content) = content else {
                return self.hatched(pane);
            };
            let body = div().flex().flex_1().min_w_0().overflow_hidden();
            pane.child(div().w(gutter + px(line::SIGN)).flex_shrink_0())
                .child(body.child(content.relative().left(-self.x).flex_shrink_0()))
        };
        let row = div().flex().w_full().h(px(self.tall)).whitespace_nowrap();
        let [old, new] = sides;
        match self.layout {
            Layout::Split => self.columns(row, pane(old, self.gutter), pane(new, self.gutter)),
            Layout::Unified => row.child(pane(new, self.old_gutter + self.gutter)),
        }
    }
}
