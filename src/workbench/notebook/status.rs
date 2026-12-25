//! The host only owns provider caches for cells currently on screen.
use super::*;
use crate::workbench::locale::Tooltip;
use crate::{
    host::notebook::StatusItem,
    workbench::view::{
        roles::{self, Spoken as _},
        status::glyphs,
    },
};
use gpui::{Div, Role, Stateful, div, px, rgb};

/// Whether two cells have the same labels, which come with a new target.
pub(super) fn same(a: &Option<Box<Bar>>, b: &Option<Box<Bar>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.target == b.target,
        (a, b) => a.is_none() && b.is_none(),
    }
}

#[derive(Clone, PartialEq)]
struct Target {
    id: String,
    index: usize,
    handle: u64,
    revision: u64,
}

#[derive(Clone)]
pub(super) struct Bar {
    target: Target,
    left: Vec<StatusItem>,
    right: Vec<StatusItem>,
    glyphs: BTreeMap<char, Vec<u8>>,
    #[cfg(feature = "smoke")]
    bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

fn show_status(mode: Option<&str>, running: bool, success: Option<bool>) -> bool {
    match mode {
        Some("hidden") => false,
        Some("visibleAfterExecute") => running || success.is_some(),
        _ => true,
    }
}

impl Bar {
    pub(super) fn from_update(
        id: String,
        index: usize,
        handle: u64,
        revision: u64,
        left: Vec<StatusItem>,
        right: Vec<StatusItem>,
    ) -> Option<Box<Self>> {
        if left.is_empty() && right.is_empty() {
            return None;
        }
        let glyphs = glyphs(left.iter().chain(&right).flat_map(|item| &item.parts));
        Some(Box::new(Self {
            target: Target {
                id,
                index,
                handle,
                revision,
            },
            left,
            right,
            glyphs,
            #[cfg(feature = "smoke")]
            bounds: Vec::new(),
        }))
    }

    pub(super) fn visible(&self, mode: Option<&str>, index: usize, cell: &Cell) -> bool {
        self.target.index == index
            && self.target.handle == cell.handle
            && show_status(mode, cell.running, cell.success)
    }

    pub(super) fn render(
        &self,
        app: &Workbench,
        width: f32,
        keys: Option<parts::Keys>,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let colors = crate::theme::palette(cx);
        let item = |index: usize, entry: &StatusItem| -> Stateful<Div> {
            let label = div()
                .id(("cell-status", index))
                .flex()
                .items_center()
                .h_full()
                .min_w_0()
                .max_w(px(width * 0.5))
                .px(px(4.))
                .rounded(px(3.))
                .overflow_hidden();
            let words = entry.parts.iter().filter_map(|part| match part {
                host::StatusPart::Text { text } => Some(&**text),
                host::StatusPart::Icon { .. } => None,
            });
            let mut words = roles::words(words);
            if words.is_empty() {
                words = entry.tooltip.clone().unwrap_or_default();
            }
            let label = match entry.action {
                Some(_) => label.named(Role::Button, words),
                None => label.role(Role::Label).aria_value(words),
            };
            let label = app
                .status_label(label, &entry.parts, &self.glyphs, colors.dim)
                .when_some(entry.tooltip.clone(), |s, tooltip| {
                    s.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                        .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
                })
                .when_some(entry.action, |s, action| {
                    let target = self.target.clone();
                    s.cursor_pointer()
                        .hover(|s| s.hovered(colors).text_color(rgb(colors.bright)))
                        .on_click(cx.listener(move |app, _, window, cx| {
                            cx.stop_propagation();
                            app.click_cell_status(&target, action, window, cx);
                        }))
                });
            match entry.action {
                Some(_) => parts::by_key(keys, format!("status-{index}"), label, cx),
                None => label,
            }
        };
        let bar = div()
            .flex()
            .items_center()
            .h(px(22.))
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .gap(px(3.))
            .overflow_hidden()
            .children(self.left.iter().enumerate().map(|(i, e)| item(i, e)))
            .child(div().flex_1())
            .children(
                self.right
                    .iter()
                    .enumerate()
                    .map(|(i, e)| item(self.left.len() + i, e)),
            );
        #[cfg(feature = "smoke")]
        let bar = {
            let target = self.target.clone();
            bar.on_children_prepainted(cx.processor(move |app, bounds, _, _| {
                if let Some(ix) = app.notebook_by_id(&target.id)
                    && let Tab::Notebook(book) = &mut app.tabs[ix]
                    && let Some(bar) = book
                        .cells
                        .get_mut(target.index)
                        .and_then(|cell| cell.status.as_mut())
                    && bar.target == target
                {
                    bar.bounds = bounds;
                }
            }))
        };
        bar
    }
}

impl Notebook {
    // A row can move offscreen before the host clears its old index. Do not
    // retain stale native labels if a later splice moves the cell back.
    pub(super) fn clear_moved_status(&mut self) {
        for (index, cell) in self.cells.iter_mut().enumerate() {
            if cell
                .status
                .as_ref()
                .is_some_and(|bar| bar.target.index != index)
            {
                cell.status = None;
            }
        }
    }
}

impl Workbench {
    pub(super) fn sync_notebook_viewport(&mut self, view: &str) {
        let Some(book) = self.view_mut(view) else {
            return;
        };
        let start = book.scroll.top_item().min(book.cells.len());
        let end = (book.scroll.bottom_item() + 1).min(book.cells.len());
        let range = start..end;
        if book.disconnected || book.viewport.as_ref() == Some(&range) {
            return;
        }
        book.viewport = Some(range);
        let event = json!({"type":"notebook","op":"viewport","id":book.id,"view":view,
            "start":start,"end":end});
        self.send(event);
    }

    fn click_cell_status(
        &mut self,
        target: &Target,
        action: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.notebook_by_id(&target.id) else {
            return;
        };
        let Tab::Notebook(book) = &self.tabs[ix] else {
            return;
        };
        let Some(cell) = book.cells.get(target.index) else {
            return;
        };
        if cell.status.as_ref().is_none_or(|bar| bar.target != *target) {
            return;
        }
        let focus = cell.editor.focus_handle(cx);
        if ix != self.active {
            self.activate(ix, window, cx);
        }
        window.focus(&focus, cx);
        self.send(
            json!({"type":"notebook","op":"statusClick","id":target.id,"index":target.index,
            "handle":target.handle,"revision":target.revision,"action":action}),
        );
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    pub(in crate::workbench) fn status_points(
        &self,
        index: usize,
    ) -> Option<[gpui::Point<gpui::Pixels>; 2]> {
        let bar = self.cells.get(index)?.status.as_ref()?;
        Some([bar.bounds.first()?.center(), bar.bounds.last()?.center()])
    }

    pub(in crate::workbench) fn has_status(&self, index: usize) -> bool {
        self.cells
            .get(index)
            .is_some_and(|cell| cell.status.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honors_cell_status_visibility_and_keeps_failed_runs_visible() {
        assert!(show_status(None, false, None));
        assert!(show_status(Some("visible"), false, None));
        assert!(!show_status(Some("hidden"), true, Some(true)));
        let after = Some("visibleAfterExecute");
        assert!(!show_status(after, false, None));
        assert!(show_status(after, true, None));
        assert!(show_status(after, false, Some(false)));
    }

    #[test]
    fn empty_status_removes_the_bar_and_command_zero_is_clickable() {
        let event: NotebookEvent = serde_json::from_value(json!({
            "id":"book", "op":"status", "handle":17, "index":4, "revision":3,
            "left":[{"parts":[{"icon":"\u{ea6d}","iconId":"search"},{"text":" Inspect"}],"action":0}],
            "right":[{"parts":[{"text":"Ready"}]}]
        })).unwrap();
        let Action::Status {
            index,
            handle,
            revision,
            left,
            right,
        } = event.action
        else {
            panic!()
        };
        let bar = Bar::from_update(event.id, index, handle, revision, left, right).unwrap();
        assert_eq!(bar.left[0].action, Some(0));
        assert_eq!(bar.right[0].action, None);
        assert_eq!(bar.glyphs.len(), 1);
        assert!(
            Bar::from_update("book".into(), index, handle, revision + 1, vec![], vec![]).is_none()
        );
    }
}
