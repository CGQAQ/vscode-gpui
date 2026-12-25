//! What the viewer shows, for the desktop workflows.
use super::*;

#[derive(Debug)]
pub(in crate::workbench) struct Shown {
    /// The header, such as `1/3: @@ -2,1 +2,1 @@`.
    pub header: String,
    /// The chosen line.
    pub line: usize,
    pub count: usize,
    /// What a screen reader says about the chosen line.
    pub words: String,
}

impl Workbench {
    /// The viewer of the comparison in front, if it is open.
    pub(in crate::workbench) fn viewer_shown(&self) -> Option<Shown> {
        let state = &self.front_comparison()?.state;
        let (page, line) = state.read()?;
        let (at, count) = state.viewer_place()?;
        Some(Shown {
            header: page.text(Line::Header),
            line: at,
            count,
            words: page.words(line),
        })
    }

    /// Where a line or the button is in the window, in a tab of its own.
    pub(in crate::workbench) fn viewer_spot(&self, line: Option<usize>) -> (f32, f32) {
        let state = &self.front_comparison().unwrap().state;
        let handle = state.viewer.scroll.0.borrow().base_handle.clone();
        let bounds = handle.bounds();
        let (x, y) = match line {
            Some(line) => {
                let y = handle.offset().y + px(state.tall() * (line as f32 + 0.5));
                (bounds.left() + px(200.), bounds.top() + y)
            }
            None => (bounds.right() - px(26.), bounds.top() + px(12.)),
        };
        (x.into(), y.into())
    }
}
