use super::*;
use editor_layout::Direction::{self, Down, Left, Right, Up};

pub(super) fn indexed_alias(id: &str) -> Option<&'static str> {
    Some(match id.strip_prefix("workbench.action.focus")? {
        "FirstEditorGroup" => "group.first",
        "SecondEditorGroup" => "group.second",
        "ThirdEditorGroup" => "group.third",
        "FourthEditorGroup" => "group.fourth",
        "FifthEditorGroup" => "group.fifth",
        "SixthEditorGroup" => "group.sixth",
        "SeventhEditorGroup" => "group.seventh",
        "EighthEditorGroup" => "group.eighth",
        "LastEditorGroup" => "group.last",
        "NextGroup" => "group.next",
        "PreviousGroup" => "group.previous",
        _ => return None,
    })
}

#[derive(Clone, Copy)]
enum Navigation {
    Focus(Direction, bool),
    Move(Direction),
}

fn directional(id: &str) -> Option<Navigation> {
    if let Some(axis) = id.strip_prefix("workbench.action.moveActiveEditorGroup") {
        return Some(Navigation::Move(match axis {
            "Left" => Left,
            "Right" => Right,
            "Up" => Up,
            "Down" => Down,
            _ => return None,
        }));
    }
    let name = id.strip_prefix("workbench.action.focus")?;
    let (axis, wrap) = match name.strip_suffix("GroupWithoutWrap") {
        Some(axis) => (axis, false),
        None => (name.strip_suffix("Group")?, true),
    };
    Some(Navigation::Focus(
        match axis {
            "Left" => Left,
            "Right" => Right,
            "Above" => Up,
            "Below" => Down,
            _ => return None,
        },
        wrap,
    ))
}

pub(super) fn handles(id: &str) -> bool {
    indexed_alias(id).is_some() || directional(id).is_some()
}

impl Workbench {
    pub(super) fn focus_group_at(&mut self, group: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.groups.selected(group) {
            self.activate(ix, false, w, cx);
        } else if self.groups.focus_empty(group) {
            self.activate(NO_EDITOR, false, w, cx);
        }
    }

    pub(super) fn group_extent(&self, w: &Window) -> [f32; 2] {
        let (_, mut extent) = self.editor_area(w);
        if let Some(center) = self.centered_widths(extent[0]) {
            extent[0] = center.editor;
        }
        extent
    }

    pub(super) fn navigate_group(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(action) = indexed_alias(id) {
            self.group_command(action, w, cx);
            return;
        }
        let focused = self.groups.focused();
        let extent = self.group_extent(w);
        let recent = self.groups.recent_groups();
        let neighbor = |dir, wrap| {
            self.groups
                .layout
                .directional_neighbor(focused, extent, dir, wrap, &recent)
        };
        match directional(id) {
            Some(Navigation::Focus(dir, wrap)) => {
                self.focus_group_at(neighbor(dir, wrap).unwrap_or(focused), w, cx);
            }
            Some(Navigation::Move(dir)) => {
                // When there is no group on this edge, make a new row or
                // column beside an existing group on the other axis.
                let fallback = if dir.stacked() {
                    [Left, Right]
                } else {
                    [Up, Down]
                };
                let Some(target) = neighbor(dir, false)
                    .or_else(|| fallback.into_iter().find_map(|axis| neighbor(axis, false)))
                else {
                    return;
                };
                if self.groups.move_focused_group(target, dir) {
                    self.resizing = None;
                    self.focus_group_at(self.groups.focused(), w, cx);
                }
            }
            None => {}
        }
    }
}
