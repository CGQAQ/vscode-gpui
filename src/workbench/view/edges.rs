//! The edges of the side bars and the panel. A part closes when its edge comes
//! too close to the end of the window, and opens again on the way back. A
//! double click on an edge gives what is beside it its usual size.
use super::*;
use crate::workbench::{
    explorer::sections::Section,
    panel_position::{Layout, Position},
    parts::Part,
    view_locations::Builtin,
};
use gpui_kit::component::ActiveTheme;

/// The smallest widths of the side bars.
const PRIMARY: f32 = 155.;
const SECONDARY: f32 = 260.;
/// A side bar gets at least this width with a double click.
const USUAL: f32 = 300.;
/// Views with settings and buttons in their rows need more.
const WIDE: f32 = 400.;
/// Beside the names in a list.
const MARGIN: f32 = 16.;
const ROW: f32 = 22.;

/// Half of the smallest size is still open.
pub(in crate::workbench) fn stays(size: f32, least: f32) -> bool {
    size >= least - (least / 2.).floor()
}

/// Whether there is room behind an edge at the end of the window where the
/// mouse can take it.
fn within_reach(room: f32, w: &Window) -> bool {
    room > 0. || w.is_fullscreen()
}

fn height(list: &UniformListScrollHandle) -> f32 {
    f32::from(list.0.borrow().base_handle.bounds().size.height)
}

impl Workbench {
    pub(super) fn drag_side_bar(
        &mut self,
        (side, before): (Side, f32),
        x: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let primary = side == Side::Primary;
        let edge = match self.side_right() == primary {
            true => f32::from(w.viewport_size().width) - x,
            false => x,
        };
        let (size, least) = match primary {
            true => (edge - self.activity_width(), PRIMARY),
            false => (edge, SECONDARY),
        };
        let open = stays(size, least);
        // It comes back as wide as it was.
        let width = if open { size.max(least) } else { before };
        match primary {
            true => self.sidebar_width = width,
            false => self.secondary.width = width,
        }
        self.snap(side, open, w, cx);
    }

    /// Open or close a part while its edge is dragged.
    pub(in crate::workbench) fn snap(
        &mut self,
        side: Side,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.side_open(side) == open {
            return;
        }
        let part = match side {
            Side::Primary => Part::Primary,
            Side::Secondary => Part::Secondary,
            Side::Panel => Part::Panel,
        };
        let held = self.focused_part(w, cx) == Some(part);
        self.open_side(side, open);
        if side == Side::Panel {
            self.panel_placement.maximized &= !open;
            self.sync_terminal_selection();
        }
        self.load_views();
        self.sync_panels();
        if held && !open {
            self.focus_editor(w, cx);
        }
    }

    pub(super) fn press_side_edge(
        &mut self,
        side: Side,
        event: &gpui::MouseDownEvent,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        // Two clicks beside the rows of Explorer would create a file.
        cx.stop_propagation();
        let width = match side {
            Side::Primary => &mut self.sidebar_width,
            _ => &mut self.secondary.width,
        };
        if event.click_count != 2 {
            self.resizing = Some(Resize::Side(side, *width));
            return;
        }
        self.resizing = None;
        if self.side_open(side) {
            let usual = self.usual_width(side, w, cx);
            match side {
                Side::Primary => self.sidebar_width = usual,
                _ => self.secondary.width = usual,
            }
        }
        cx.notify();
    }

    pub(super) fn press_panel_edge(
        &mut self,
        layout: Layout,
        event: &gpui::MouseDownEvent,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if event.click_count != 2 {
            let pointer = [f32::from(event.position.x), f32::from(event.position.y)];
            let stored = [self.panel_placement.width, self.bottom_height];
            self.resizing = Some(Resize::Panel(layout.drag(pointer, stored)));
            return;
        }
        self.resizing = None;
        if self.bottom_visible {
            let size = match layout.position.vertical() {
                true => self.usual_width(Side::Panel, w, cx),
                false => f32::from(w.viewport_size().height) * 0.4,
            };
            self.set_panel_size(layout, size);
        }
        cx.notify();
    }

    /// The width that shows all names of the view in a part.
    fn usual_width(&self, side: Side, w: &Window, cx: &gpui::App) -> f32 {
        let needed = match self.shown_builtin(side) {
            Some(Builtin::Extensions | Builtin::Git | Builtin::Testing) => WIDE,
            Some(Builtin::Explorer) if self.files_open() => self.widest_file(w, cx) + MARGIN,
            _ => 0.,
        };
        needed.max(USUAL).round()
    }

    /// Where the longest name in the visible rows of Explorer ends.
    fn widest_file(&self, w: &Window, cx: &gpui::App) -> f32 {
        let (top, high) = {
            let list = self.tree_scroll.0.borrow();
            (list.base_handle.offset().y, list.base_handle.bounds().size)
        };
        let first = (-f32::from(top) / ROW).max(0.) as usize;
        let count = (f32::from(high.height) / ROW).ceil() as usize + 1;
        let font = gpui::font(cx.theme().font_family.clone());
        let rows = self.workspace.rows().iter().skip(first).take(count);
        rows.map(|entry| {
            let text = self.explorer_name(entry);
            let run = gpui::TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = w
                .text_system()
                .shape_line(text.into(), px(13.), &[run], None);
            self.name_start(entry) + f32::from(line.width)
        })
        .fold(0., f32::max)
    }

    /// Give a section of Explorer as much room as the open one above it.
    pub(super) fn even_section(&mut self, section: Section) {
        let own = match section {
            Section::Outline => height(&self.outline.scroll),
            Section::Timeline => height(&self.timeline.scroll),
            Section::OpenEditors => return,
        };
        let outline = section == Section::Timeline && self.section_open(Section::Outline);
        let above = match outline {
            true => height(&self.outline.scroll),
            false if self.files_open() => height(&self.tree_scroll),
            false => return,
        };
        let even = (own + above) / 2.;
        self.sections.set_height(section, even);
        if outline {
            self.sections.set_height(Section::Outline, even);
        }
    }

    /// Give the graph as much room as the changes above it.
    pub(super) fn even_graph(&mut self, w: &Window) {
        let even = (height(&self.graph.scroll) + height(&self.changes.scroll)) / 2.;
        let whole = f32::from(w.viewport_size().height);
        let drag = crate::workbench::source_control::graph::Drag {
            height: even,
            from: 0.,
        };
        self.drag_graph(drag, 0., whole);
    }

    /// The edges of closed parts, where the mouse can open them again. At the
    /// end of the window that is only possible in full screen.
    pub(super) fn closed_edges(
        &self,
        layout: Layout,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let size = w.viewport_size().map(f32::from);
        let columns = self.columns();
        let top = self.window_top();
        let below = self.status_height();
        let half = self.sash_size() / 2.;
        let mut edges = vec![];
        if self.secondary_maximized() {
            return edges;
        }
        for side in [Side::Primary, Side::Secondary] {
            let right = (side == Side::Primary) == self.side_right();
            let room = columns.rail[usize::from(right)];
            if self.side_open(side) || !within_reach(room, w) {
                continue;
            }
            let edge = match side {
                Side::Primary => self.primary_edge(cx),
                _ => self.secondary_edge(cx),
            };
            let edge = edge.absolute().top(px(top)).bottom(px(below));
            edges.push(match right {
                true => edge.right(px(room - half)),
                false => edge.left(px(room - half)),
            });
        }
        if !self.bottom_visible {
            let [left, right] = columns.outer();
            let side = layout.position;
            let room = match side {
                Position::Left => left,
                Position::Right => right,
                Position::Top => top,
                Position::Bottom => below,
            };
            if within_reach(room, w) {
                let edge = self.panel_edge(layout, cx).absolute();
                let edge = match side.vertical() {
                    true => edge.top(px(top)).h(px(size.height - top - below)),
                    false => edge.left(px(left)).w(px(size.width - left - right)),
                };
                edges.push(match side {
                    Position::Left => edge.left(px(room - half)),
                    Position::Right => edge.right(px(room - half)),
                    Position::Top => edge.top(px(room - half)),
                    Position::Bottom => edge.bottom(px(room - half)),
                });
            }
        }
        edges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_closes_below_half_of_its_smallest_size() {
        for (size, least, open) in [
            (155., 155., true),
            (78., 155., true),
            (77., 155., false),
            (130., 260., true),
            (129., 260., false),
            (0., 95., false),
            (-40., 95., false),
        ] {
            assert_eq!(stays(size, least), open, "{size} of {least}");
        }
    }
}
