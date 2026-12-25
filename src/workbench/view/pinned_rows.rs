//! How the rows at the top of a tree look. They are the same as in the list.
use super::*;
use crate::workbench::list_commands::List;
use crate::workbench::view_locations::Side;

pub(in crate::workbench) struct Look {
    pub back: u32,
    pub edge: Option<u32>,
    pub accent: u32,
}

impl Workbench {
    pub(in crate::workbench) fn pin_look(&self, list: List, cx: &gpui::App) -> Look {
        let colors = theme::palette(cx);
        let below = match list {
            List::Problems | List::Comments | List::Refactor => true,
            List::Tree(ix) => self.view_locations.side(&self.trees[ix].0.id) == Side::Panel,
            _ => false,
        };
        let (back, group) = match list {
            List::Listed(_) => {
                let back = theme::named_color(cx, "multiDiffEditor.background", colors.editor);
                (back.unwrap_or(colors.editor), None)
            }
            List::Crumbs => (colors.picker, None),
            _ if below => (colors.panel, Some("panelStickyScroll")),
            _ => (colors.sidebar, Some("sideBarStickyScroll")),
        };
        let named = |part| theme::named_color(cx, &format!("{}.{part}", group?), back);
        Look {
            back: named("background").unwrap_or(back),
            edge: named("border"),
            accent: colors.accent,
        }
    }

    pub(in crate::workbench) fn pinned_row(
        &mut self,
        list: List,
        row: usize,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        match list {
            List::Files => {
                let entry = self.workspace.rows().get(row)?;
                Some(self.explorer_row(row, entry, cx))
            }
            List::Outline => self.outline_row(row, cx),
            List::Search => self.search_row(row, self.search_wide(), cx),
            List::Problems => Some(self.problem_row(row, cx)),
            List::Comments => self.comment_row(row, cx),
            List::Refactor => {
                let live = self.refactor.live.as_ref()?;
                Some(self.refactor_row(live, row, cx))
            }
            List::Crumbs => self.crumb_row(row, cx),
            List::Tree(ix) => Some(self.tree_item(ix, row, self.tree_marks(ix, w), cx)),
            List::Changes => self.change_line(row, false, cx),
            List::Listed(page) => self.contents_row(page, row, cx),
            List::Tests => {
                self.testing.items.get(row)?;
                Some(self.test_row(row, cx))
            }
            List::Editors
            | List::Timeline
            | List::Calls
            | List::Extensions(_)
            | List::Graph
            | List::Coverage
            | List::References
            | List::Values(_)
            | List::Stack
            | List::Points
            | List::Scripts => None,
        }
    }

    /// An arrow that belongs to its row. At the top it closes the row, where a
    /// click goes to its place.
    pub(super) fn fold_mark(
        &self,
        (list, row): (List, usize),
        mark: gpui::Svg,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mark = div().id("fold").flex_shrink_0().child(mark);
        mark.when(self.is_pinned(list, row), |s| {
            s.on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.fold_pinned(list, row, w, cx);
            }))
        })
    }
}
