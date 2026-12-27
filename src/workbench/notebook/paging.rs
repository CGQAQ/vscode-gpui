//! Page keys, and the keyboard in the outputs of a cell.
use super::*;
use gpui::{Focusable as _, KeyDownEvent, Pixels, point, px};
use preview::Output;
use renderer::Live;

pub(super) const PAGE_DOWN: &str = "list.focusPageDown";
pub(super) const PAGE_UP: &str = "list.focusPageUp";
pub(super) const INTO_OUTPUT: &str = "notebook.cell.focusInOutput";
pub(super) const OUT_OF_OUTPUT: &str = "notebook.cell.focusOutOutput";
/// The host remembers which kernels were used last.
const FORGET_KERNELS: &str = "notebook.clearNotebookKernelsMRUCache";

/// Moves in the text of a cell, and the same ones in files.
const MOVES: [(&str, &str); 4] = [
    ("notebook.cell.cursorPageUp", "cursorPageUp"),
    ("notebook.cell.cursorPageUpSelect", "cursorPageUpSelect"),
    ("notebook.cell.cursorPageDown", "cursorPageDown"),
    ("notebook.cell.cursorPageDownSelect", "cursorPageDownSelect"),
];

/// How many lines a page has in a list of this height.
fn page(height: f32, line: f32) -> usize {
    (((height / line.max(1.)) as usize).saturating_sub(2)).max(1)
}

/// The cell to select a page further, from their places in the list. The
/// second value is how far the list scrolls for that.
fn turn(places: &[(usize, f32, f32)], focus: usize, view: (f32, f32), down: bool) -> (usize, f32) {
    let (top, height) = view;
    let end = places.last().map_or(0., |(_, _, end)| *end);
    // The last cell that ends in view, or the first one that starts there.
    let edge = |top: f32| {
        let whole = |(_, start, end): &&(usize, f32, f32)| match down {
            true => *end <= top + height,
            false => *start >= top,
        };
        let found = match down {
            true => places.iter().rev().find(whole),
            false => places.iter().find(whole),
        };
        found.map(|(cell, ..)| *cell)
    };
    let is_further = |cell: &usize| if down { *cell > focus } else { *cell < focus };
    if let Some(cell) = edge(top).filter(is_further) {
        return (cell, top);
    }
    let next = if down { top + height } else { top - height };
    let next = next.clamp(0., (end - height).max(0.));
    if next == top {
        // At the end of the list.
        let last = if down { places.last() } else { places.first() };
        let cell = last.map(|(cell, ..)| *cell).filter(is_further);
        return (cell.unwrap_or(focus), top);
    }
    (edge(next).filter(is_further).unwrap_or(focus), next)
}

impl Notebook {
    /// Select a cell that is a page further, and scroll there.
    pub(super) fn turn_page(&mut self, down: bool) {
        let view = self.scroll.bounds();
        let offset = self.scroll.offset();
        let hidden = self.hidden();
        let shown = (0..self.cells.len()).filter(|index| !hidden.contains(index));
        let places: Vec<_> = shown
            .filter_map(|index| {
                let cell = self.scroll.bounds_for_item(index)?;
                let edge = |y: Pixels| f32::from(y - view.top());
                Some((index, edge(cell.top()), edge(cell.bottom())))
            })
            .collect();
        let at = (-f32::from(offset.y), f32::from(view.size.height));
        let (cell, top) = turn(&places, self.selection.focus, at, down);
        self.choose(cell);
        self.scroll.set_offset(point(offset.x, px(-top)));
        self.sticky.keep(cell);
    }

    /// Give the keyboard to the outputs of the selected cell. A web page in
    /// them takes it itself.
    pub(super) fn focus_outputs(&self, w: &mut Window, cx: &mut App) -> bool {
        let Some(cell) = self.cells.get(self.selection.focus) else {
            return false;
        };
        if !cell.has_output() || cell.look.output {
            return false;
        }
        let page = cell.rendered.iter().find_map(|part| match &part.output {
            Output::Page(page) => match &page.live {
                Live::Shown(browser) => Some(browser.panel.focus_handle(cx)),
                _ => None,
            },
            _ => None,
        });
        if let Some(focus) = page.as_ref().or(self.outputs.as_ref()) {
            w.focus(focus, cx);
        }
        true
    }

    /// Whether the outputs of the selected cell have the keyboard, or
    /// something in them.
    pub(super) fn in_outputs(&self, w: &Window, cx: &App) -> bool {
        let outputs = self.outputs.as_ref();
        outputs.is_some_and(|focus| focus.contains_focused(w, cx))
    }

    /// Whether the list of cells or an output has the keyboard.
    pub(in crate::workbench) fn has_cell_keys(&self, w: &Window, cx: &App) -> bool {
        self.has_list_keys(w) || self.in_outputs(w, cx)
    }

    pub(in crate::workbench) fn in_other_text(&self, w: &Window, cx: &App) -> bool {
        let mut cells = self.cells.iter().enumerate();
        cells.any(|(ix, cell)| {
            ix != self.selection.focus && cell.editor.focus_handle(cx).is_focused(w)
        })
    }
}

impl Workbench {
    /// The commands that do not change the cells. A page in the text of a cell
    /// is as high as the notebook.
    pub(super) fn page_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if id == INTO_OUTPUT {
            if let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active)
                && book.focus_outputs(w, cx)
            {
                book.select_outputs(None);
                book.in_text = false;
                cx.notify();
            }
            return true;
        }
        if id == FORGET_KERNELS {
            self.send(json!({"type":"command","id":id}));
            return true;
        }
        let Some((_, name)) = MOVES.iter().find(|(command, _)| *command == id) else {
            return false;
        };
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return true;
        };
        let cell = book.cells.get(book.selection.focus);
        let (path, language) = cell.map_or((None, ""), |cell| (cell.doc.place(), &*cell.language));
        let line = self.metrics(path, language).height;
        let height = f32::from(book.scroll.bounds().size.height);
        let args = json!({"pageSize": page(height, line)});
        self.move_cursor(name, &args, false, w, cx);
        true
    }

    /// Keys that scroll while the outputs of a cell have the keyboard.
    pub(super) fn scroll_outputs(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        if event.keystroke.modifiers.modified() {
            return;
        }
        let parts = book.cells.get(book.selection.focus);
        let parts = parts.map_or(&[][..], |cell| &cell.rendered);
        // An output that scrolls takes the keys before the notebook does.
        let own = parts
            .iter()
            .find(|part| part.scroll.max_offset().y > px(0.));
        let scroll = own.map_or(book.scroll.handle(), |part| &part.scroll);
        let line = px(self.metrics(book.path.as_deref(), "").height);
        let whole = scroll.bounds().size.height;
        let most = scroll.max_offset().y;
        let offset = scroll.offset();
        let y = match event.keystroke.key.as_str() {
            "up" => offset.y + line,
            "down" => offset.y - line,
            "pageup" => offset.y + whole - line,
            "pagedown" => offset.y - whole + line,
            "home" => px(0.),
            "end" => -most,
            _ => return,
        };
        scroll.set_offset(point(offset.x, y.clamp(-most, px(0.))));
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// How far the first output of a cell is scrolled.
    pub(in crate::workbench) fn output_offset(&self, index: usize) -> f32 {
        self.cells[index].rendered[0].scroll.offset().y.into()
    }

    /// Save what the first page of a cell looks like.
    #[cfg(windows)]
    pub(in crate::workbench) fn picture_page(
        &self,
        index: usize,
        path: &std::path::Path,
        done: impl FnOnce() + 'static,
    ) {
        let page = self.cells[index].pages().next().unwrap();
        let Live::Shown(browser) = &page.live else {
            panic!("there is no page");
        };
        browser.panel.picture(path, done).unwrap();
    }

    /// Run a script in the first page of a cell.
    pub(in crate::workbench) fn ask_page(
        &self,
        index: usize,
        script: &str,
        answer: std::sync::mpsc::Sender<String>,
    ) {
        if let Some(page) = self.cells[index].pages().next()
            && let Live::Shown(browser) = &page.live
        {
            let send = move |text| drop(answer.send(text));
            browser.panel.probe(script, send).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_two_lines_less_than_the_list() {
        assert_eq!(page(400., 20.), 18);
        assert_eq!(page(30., 20.), 1);
        assert_eq!(page(0., 0.), 1);
    }

    #[test]
    fn page_keys_go_to_the_edge_and_then_scroll() {
        // Ten cells of 100, and one that a folded heading hides.
        let places: Vec<_> = (0..11)
            .filter(|cell| *cell != 4)
            .enumerate()
            .map(|(row, cell)| (cell, 100. * row as f32, 100. * (row + 1) as f32))
            .collect();
        let down = |focus, top| turn(&places, focus, (top, 350.), true);
        let up = |focus, top| turn(&places, focus, (top, 350.), false);
        assert_eq!(down(0, 0.), (2, 0.));
        assert_eq!(down(2, 0.), (7, 350.));
        assert_eq!(down(7, 350.), (10, 650.));
        assert_eq!(down(10, 650.), (10, 650.));
        assert_eq!(up(10, 650.), (8, 650.));
        assert_eq!(up(8, 650.), (3, 300.));
        assert_eq!(up(3, 0.), (0, 0.));
        assert_eq!(up(0, 0.), (0, 0.));
        // A cell that is higher than the view.
        let tall = [(0, 0., 900.), (1, 900., 1000.)];
        assert_eq!(turn(&tall, 0, (0., 300.), true), (0, 300.));
        assert_eq!(turn(&tall, 0, (700., 300.), true), (1, 700.));
        assert_eq!(turn(&[], 0, (0., 300.), true), (0, 0.));
    }

    #[test]
    fn every_move_is_a_command() {
        for (id, _) in MOVES {
            assert!(commands::handles(id), "{id}");
        }
        assert!(commands::handles(INTO_OUTPUT) && commands::handles(OUT_OF_OUTPUT));
    }
}
