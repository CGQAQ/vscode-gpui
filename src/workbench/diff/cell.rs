//! A comparison inside of a cell of a notebook: only its lines, as high as they
//! are, with the colors of their language.
use super::{sides::Marks, *};
use gpui::Hsla;
use gpui_kit::component::input::Rope;

/// Longer texts scroll inside of the cell.
const LINES: usize = 100;

pub(super) fn height(rows: usize, tall: f32) -> Pixels {
    px(tall * rows.min(LINES) as f32)
}

/// A text for `cell`.
pub(in crate::workbench) fn code(text: &str) -> Rope {
    Rope::from(sides::plain(text))
}

impl DiffEditor {
    /// `code` has the same texts as the comparison.
    pub(in crate::workbench) fn cell(
        &self,
        (options, font): (Options, Font),
        width: f32,
        (language, code): (&str, &[Rope; 2]),
        cx: &mut Context<Workbench>,
    ) -> Div {
        let state = &self.state;
        state.set_look(options, font);
        if !state.measured.get() {
            state.width.set(px(width));
        }
        for (side, text) in code.iter().enumerate() {
            let Some(parse) = state.colors[side].borrow_mut().parse(language, text) else {
                continue;
            };
            let work = cx.background_spawn(async move { parse.run() });
            let state = state.clone();
            cx.spawn(async move |this, cx| {
                let done = work.await;
                state.colors[side].borrow_mut().parsed(done);
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let paint = Paint {
            state: state.clone(),
            marks: code.each_ref().map(|text| Marks {
                text: text.clone(),
                ..Default::default()
            }),
            theme: cx.theme().highlight_theme.clone(),
            hover: Hsla::default(),
            tones: super::sides::tones(cx),
            brackets: Default::default(),
            cursor: None,
            live: false,
        };
        self.show(true, None, Some(paint), cx)
    }

    /// Show cells in place of the texts, which nobody sees then.
    pub(in crate::workbench) fn show_cells(&mut self, cells: notebook::compare::Cells) {
        self.cells = Some(Box::new(cells));
        self.texts = None;
    }

    /// Compare the same texts with other rules, away from the UI thread.
    pub(in crate::workbench) fn again(
        &self,
        rules: Rules,
    ) -> impl FnOnce() -> Prepared + Send + use<> {
        let (old, new) = (self.state.old.clone(), self.state.new.clone());
        move || Prepared(Model::with(old, new, rules))
    }

    pub(in crate::workbench) fn take(&self, Prepared(model): Prepared) {
        self.state.replace(Arc::new(model));
    }
}
