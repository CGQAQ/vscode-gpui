//! Editor moves keep the document and undo history in Workbench.tabs intact.
use super::*;
use editor_layout::Direction::{self, Down, Left, Right, Up};

#[derive(Clone, Copy)]
enum Action<'a> {
    New(Direction),
    Tab(&'a str),
    Group(&'a str),
}

fn action<'a>(id: &str, args: &'a Value) -> Option<Action<'a>> {
    if id == "moveActiveEditor" {
        let to = args["to"].as_str().unwrap_or("right");
        return Some(if args["by"] == "group" {
            Action::Group(to)
        } else {
            Action::Tab(to)
        });
    }
    Some(match id.strip_prefix("workbench.action.")? {
        "newGroupLeft" => Action::New(Left),
        "newGroupRight" => Action::New(Right),
        "newGroupAbove" => Action::New(Up),
        "newGroupBelow" => Action::New(Down),
        "moveEditorLeftInGroup" => Action::Tab("left"),
        "moveEditorRightInGroup" => Action::Tab("right"),
        "moveEditorToStart" => Action::Tab("first"),
        "moveEditorToEnd" => Action::Tab("last"),
        "moveEditorToLeftGroup" => Action::Group("left"),
        "moveEditorToRightGroup" => Action::Group("right"),
        "moveEditorToAboveGroup" => Action::Group("up"),
        "moveEditorToBelowGroup" => Action::Group("down"),
        "moveEditorToPreviousGroup" => Action::Group("previous"),
        "moveEditorToNextGroup" => Action::Group("next"),
        "moveEditorToFirstGroup" => Action::Group("first"),
        "moveEditorToLastGroup" => Action::Group("last"),
        _ => return None,
    })
}

pub(super) fn handles(id: &str) -> bool {
    action(id, &Value::Null).is_some()
}

fn tab_slot(to: &str, value: i32, current: usize, count: usize) -> usize {
    let last = (count - 1) as i64;
    let value = i64::from(value);
    match to {
        "first" => 0,
        "last" => last,
        "left" => current as i64 - value,
        "right" => current as i64 + value,
        "center" => last / 2,
        "position" => value - 1,
        _ => current as i64,
    }
    .clamp(0, last) as usize
}

impl Workbench {
    // Resolve a group before moving the tab. Inserting a group before the
    // source can renumber both panes, but never changes the global tab index.
    fn move_destination(&mut self, to: &str, value: i32, w: &Window) -> Option<usize> {
        let source = self.groups.focused();
        let count = self.groups.len();
        let dir = match to {
            "first" => return Some(0),
            "last" => return Some(count - 1),
            // Code - OSS indexes the lower middle group at count / 2 - 1.
            "center" => return count.is_multiple_of(2).then(|| count / 2 - 1),
            "position" => {
                return usize::try_from(value)
                    .ok()?
                    .checked_sub(1)
                    .filter(|&i| i < count);
            }
            "previous" if source > 0 => return Some(source - 1),
            "next" if source + 1 < count => return Some(source + 1),
            "previous" | "next" => {
                let side = if self
                    .settings
                    .get("workbench.editor.openSideBySideDirection", "")
                    == "down"
                {
                    Down
                } else {
                    Right
                };
                if to == "next" { side } else { side.opposite() }
            }
            "left" | "right" | "up" | "down" => {
                let dir = match to {
                    "left" => Left,
                    "right" => Right,
                    "up" => Up,
                    _ => Down,
                };
                if let Some(target) = self.groups.layout.directional_neighbor(
                    source,
                    self.group_extent(w),
                    dir,
                    false,
                    &self.groups.recent_groups(),
                ) {
                    return Some(target);
                }
                dir
            }
            _ => return None,
        };
        self.groups
            .add_empty(source, dir)
            .then(|| self.groups.focused())
    }

    pub(super) fn move_editor_command(
        &mut self,
        id: &str,
        args: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = action(id, args) else {
            return;
        };
        let source = self.groups.focused();
        if let Action::New(dir) = action {
            if self.groups.add_empty(source, dir) {
                let focus = w.focused(cx).filter(|_| {
                    self.parts.primary.contains_focused(w, cx)
                        || self.parts.secondary.contains_focused(w, cx)
                        || self.parts.panel.contains_focused(w, cx)
                });
                self.resizing = None;
                self.focus_group_at(self.groups.focused(), w, cx);
                if let Some(focus) = focus {
                    w.focus(&focus, cx);
                }
            }
            return;
        }
        let Some(ix) = self.groups.selected(source) else {
            return;
        };
        let value = args["value"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(1);
        match action {
            Action::Tab(to) => {
                let tabs = self.groups.indices(source);
                let current = tabs.iter().position(|&tab| tab == ix).unwrap();
                self.groups
                    .move_active_to_group(source, tab_slot(to, value, current, tabs.len()));
            }
            Action::Group(to) => {
                let Some(target) = self.move_destination(to, value, w) else {
                    return;
                };
                if self.groups.group_of(ix) != Some(target) {
                    self.groups
                        .insert_at(ix, target, self.groups.open_slot(target));
                    self.resizing = None;
                }
            }
            Action::New(_) => unreachable!(),
        }
        self.activate(ix, false, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_move_offsets_and_one_based_positions_are_clamped() {
        assert_eq!(tab_slot("left", i32::MIN, 0, 5), 4);
        assert_eq!(tab_slot("right", -2, 3, 5), 1);
        assert_eq!(tab_slot("position", i32::MIN, 4, 5), 0);
        assert_eq!(tab_slot("position", 3, 4, 5), 2);
        assert_eq!(tab_slot("position", i32::MAX, 0, 5), 4);
        assert_eq!(tab_slot("center", 1, 0, 4), 1);
        assert_eq!(tab_slot("center", 1, 0, 5), 2);
    }
}
