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
    font: Option<Font>,
    size: f32,
}

impl Lenses {
    pub fn lines(&self) -> LensLines {
        self.sides.each_ref().map(|side| {
            side.as_ref()
                .map(|(_, rows)| rows.keys().copied().collect())
        })
    }
}

impl DiffEditor {
    pub(super) fn lenses(&self, place: Option<&Place>, cx: &App) -> Lenses {
        let Some(app) = place.map(|place| place.workbench) else {
            return Lenses::default();
        };
        if !self.state.options.get().lenses {
            return Lenses::default();
        }
        let sides = Side::BOTH.map(|side| app.lenses_of(self.text(side)?));
        let Some(doc) = self.text(Side::New) else {
            return Lenses::default();
        };
        let path = doc.key().map(sides::subject);
        let (font, size) = (app.settings).lens_font(path, doc.language(), line::TEXT, cx);
        // They have one row, which is as high as the others.
        let size = size.min((LINE / 1.1).floor());
        Lenses { sides, font, size }
    }
}

impl Workbench {
    /// The texts of visible comparisons that ask for code lenses.
    pub(in crate::workbench) fn compared_with_lenses(&self) -> impl Iterator<Item = &Document> {
        let tabs = (0..self.groups.len()).filter_map(|group| self.groups.selected(group));
        let diffs = tabs.filter_map(|ix| match self.tabs.get(ix) {
            Some(Tab::Diff(diff, _)) if diff.state.options.get().lenses => Some(diff),
            _ => None,
        });
        // One column has the lines of the modified text only.
        diffs.flat_map(|diff| {
            let first = usize::from(diff.state.layout() == Layout::Unified);
            diff.texts().skip(first)
        })
    }
}

impl Lines {
    pub(super) fn lens_row(&self, lines: [Option<usize>; 2]) -> AnyElement {
        let Self { model, style, .. } = self;
        let widths = style.text_widths(self.state.width.get());
        let sides = Side::BOTH.map(|side| {
            let (id, rows) = self.lenses.sides[side.index()].as_ref()?;
            let line = lines[side.index()]?;
            let actions = rows.get(&line)?;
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
        let row = div().flex().w_full().h(px(LINE)).whitespace_nowrap();
        let [old, new] = sides;
        match self.layout {
            Layout::Split => {
                let middle = div().w(px(1.)).flex_shrink_0().h_full();
                row.child(self.share(Side::Old, pane(old, self.gutter)))
                    .child(middle.bg(gpui::rgba(self.inks.middle)))
                    .child(self.share(Side::New, pane(new, self.gutter)))
            }
            Layout::Unified => row.child(pane(new, self.old_gutter + self.gutter)),
        }
    }
}
