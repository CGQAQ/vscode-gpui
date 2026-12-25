//! Cells go to another place when their heading is dragged there. With Ctrl
//! held, or Option on macOS, copies go there.
use super::*;
use arrange::Entry;
use commands::Then;
use gpui::{Div, Modifiers, Stateful, div, px, relative, rgb};

#[derive(Clone)]
pub(super) struct Drag {
    view: String,
    handle: u64,
    label: SharedString,
}

impl Render for Drag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::theme::palette(cx);
        div()
            .max_w(px(320.))
            .truncate()
            .text_size(px(13.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(3.))
            .shadow_md()
            .bg(rgb(colors.tab))
            .text_color(rgb(colors.tab_text))
            .border_1()
            .border_color(rgb(colors.accent))
            .child(self.label.clone())
    }
}

fn copies(modifiers: Modifiers) -> bool {
    match cfg!(target_os = "macos") {
        true => modifiers.alt,
        false => modifiers.control,
    }
}

/// The new order of cells when some of them go in front of another one, and
/// where the first of them is then.
fn moved(len: usize, cells: &BTreeSet<usize>, to: usize) -> (Vec<usize>, usize) {
    let stay = |range: std::ops::Range<usize>| range.filter(|index| !cells.contains(index));
    let mut order: Vec<_> = stay(0..to).collect();
    let place = order.len();
    order.extend(cells);
    order.extend(stay(to..len));
    (order, place)
}

/// Neighbors of a cell that are among the wanted ones too.
fn around(cells: &BTreeSet<usize>, index: usize) -> std::ops::Range<usize> {
    let start = (0..index).rev().take_while(|at| cells.contains(at)).last();
    let end = (index..).take_while(|at| cells.contains(at)).last();
    start.unwrap_or(index)..end.unwrap_or(index) + 1
}

impl Notebook {
    pub(super) fn draggable(&self, heading: Stateful<Div>, index: usize) -> Stateful<Div> {
        let cell = &self.cells[index];
        let selected = self.selection.indices();
        let label = match selected.len() {
            count if count > 1 && selected.contains(&index) => format!("{count} cells").into(),
            _ => {
                let line = cell.sent.lines().find(|line| !line.trim().is_empty());
                SharedString::from(line.unwrap_or("Empty cell").to_owned())
            }
        };
        let drag = Drag {
            view: self.view.clone(),
            handle: cell.handle,
            label,
        };
        heading.on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
    }

    /// The upper and the lower half of a cell, while something is dragged.
    pub(super) fn drop_areas(
        &self,
        index: usize,
        options: &options::Options,
        cx: &mut Context<Workbench>,
    ) -> Vec<Div> {
        if !options.drags || !cx.has_active_drag() {
            return vec![];
        }
        let accent = crate::theme::palette(cx).accent;
        let view = self.view.clone();
        let handle = self.cells[index].handle;
        let area = |below: bool| {
            let view = view.clone();
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(relative(0.5))
                .map(|s| if below { s.bottom_0() } else { s.top_0() })
                .drag_over::<Drag>(move |s, drag, _, _| {
                    let s = s.border_color(rgb(accent));
                    match below {
                        _ if drag.handle == handle => s,
                        true => s.border_b_2(),
                        false => s.border_t_2(),
                    }
                })
                .on_drop(cx.listener(move |app, drag: &Drag, w, cx| {
                    // Another notebook has cells with the same numbers.
                    if drag.view == view {
                        app.drop_cell(drag, (handle, below), copies(w.modifiers()), w, cx);
                    }
                }))
        };
        vec![area(false), area(true)]
    }
}

impl Workbench {
    fn drop_cell(
        &mut self,
        drag: &Drag,
        (over, below): (u64, bool),
        copy: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        if book.view != drag.view || drag.handle == over || book.disconnected {
            return;
        }
        let at = |handle| book.cells.iter().position(|cell| cell.handle == handle);
        let (Some(from), Some(over)) = (at(drag.handle), at(over)) else {
            return;
        };
        let to = if below { book.end_of(over) } else { over };
        let selected = Some(book.selection.indices()).filter(|cells| cells.contains(&from));
        let dragged = selected.unwrap_or_else(|| BTreeSet::from([from]));
        let cells = book.with_folded(dragged.clone());
        let before = (book.revision, book.selection.ranges.clone());
        let mut entries = book.entries();
        let (chosen, focus) = if copy {
            let range = around(&cells, from);
            let new = book.drafts(range.clone()).into_iter().map(Entry::New);
            entries.splice(to..to, new);
            ((to..to + range.len()).collect(), to + from - range.start)
        } else {
            let (order, place) = moved(entries.len(), &cells, to);
            if order.is_sorted() {
                // The cell is there already. It still becomes the focused one.
                if !book.selection.indices().contains(&from)
                    && let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active)
                {
                    book.choose(from);
                    book.in_text = false;
                    self.settle_cells(before, Then::default(), w, cx);
                }
                return;
            }
            // The focused cell of the moved ones stays the focused one.
            let focus = Some(book.selection.focus).filter(|focus| cells.contains(focus));
            let focus = focus.unwrap_or(from);
            entries = order
                .iter()
                .map(|&index| Entry::Old(book.cells[index].handle))
                .collect();
            // What is folded below a heading stays so.
            let at = |index: usize| place + cells.range(..index).count();
            (dragged.into_iter().map(at).collect(), at(focus))
        };
        let chosen = Selection::from_indices(chosen, focus, focus);
        self.arrange(entries, vec![], |_| chosen, w, cx);
        if let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) {
            book.in_text = false;
        }
        self.settle_cells(before, Then::default(), w, cx);
    }
}

#[cfg(feature = "smoke")]
impl Workbench {
    /// Such as `1 3 below copy`: which cell goes where.
    pub(in crate::workbench) fn staged_drop(
        &mut self,
        how: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let how: Vec<_> = how.split(' ').collect();
        let handle = |at: &str| book.cells[at.parse::<usize>().unwrap()].handle;
        let drag = Drag {
            view: book.view.clone(),
            handle: handle(how[0]),
            label: SharedString::default(),
        };
        let over = (handle(how[1]), how[2] == "below");
        self.drop_cell(&drag, over, how.len() > 3, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_come_together_at_their_new_place() {
        let moved = |cells: &[usize], to| moved(6, &cells.iter().copied().collect(), to);
        assert_eq!(moved(&[1], 4), (vec![0, 2, 3, 1, 4, 5], 3));
        assert_eq!(moved(&[4], 1), (vec![0, 4, 1, 2, 3, 5], 1));
        assert_eq!(moved(&[0, 3, 5], 2), (vec![1, 0, 3, 5, 2, 4], 1));
        // A place among them is that of the first one.
        assert_eq!(moved(&[2, 3], 3), (vec![0, 1, 2, 3, 4, 5], 2));
        assert_eq!(moved(&[1], 6), (vec![0, 2, 3, 4, 5, 1], 5));
    }

    #[test]
    fn copies_take_the_neighbors_with_them() {
        let cells = BTreeSet::from([0, 2, 3, 4, 6]);
        assert_eq!(around(&cells, 3), 2..5);
        assert_eq!(around(&cells, 0), 0..1);
        assert_eq!(around(&cells, 6), 6..7);
    }
}
