//! Editor moves keep the document and undo history in Workbench.tabs intact.
use super::*;
use editor_layout::Direction::{self, Down, Left, Right, Up};

#[derive(Clone, Copy)]
enum Action<'a> {
    New(Direction),
    Duplicate(Direction),
    Copy(&'a str),
    Tab(&'a str),
    Group(&'a str),
}

fn action<'a>(id: &str, args: &'a Value) -> Option<Action<'a>> {
    if id == "copyActiveEditor" {
        // Copying within one strip would duplicate a resource in the
        // same group. Code - OSS only acts on an explicit group request.
        return (args["by"] == "group")
            .then(|| Action::Copy(args["to"].as_str().unwrap_or("right")));
    }
    if id == "moveActiveEditor" {
        let to = args["to"].as_str().unwrap_or("right");
        return Some(if args["by"] == "group" {
            Action::Group(to)
        } else {
            Action::Tab(to)
        });
    }
    Some(match id.strip_prefix("workbench.action.")? {
        "duplicateActiveEditorGroupLeft" => Action::Duplicate(Left),
        "duplicateActiveEditorGroupRight" => Action::Duplicate(Right),
        "duplicateActiveEditorGroupUp" => Action::Duplicate(Up),
        "duplicateActiveEditorGroupDown" => Action::Duplicate(Down),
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
        "splitEditorToLeftGroup" => Action::Copy("left"),
        "splitEditorToRightGroup" => Action::Copy("right"),
        "splitEditorToAboveGroup" => Action::Copy("up"),
        "splitEditorToBelowGroup" => Action::Copy("down"),
        "splitEditorToPreviousGroup" => Action::Copy("previous"),
        "splitEditorToNextGroup" => Action::Copy("next"),
        "splitEditorToFirstGroup" => Action::Copy("first"),
        "splitEditorToLastGroup" => Action::Copy("last"),
        _ => return None,
    })
}

pub(super) fn handles(id: &str) -> bool {
    id == "copyActiveEditor" || action(id, &Value::Null).is_some()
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

/// Move the tabs at these places of a strip, from left to right, one after
/// another. Each step is a tab, by its place before all of them, and its next
/// place. They don't pass each other.
fn tab_steps(to: &str, value: i32, slots: &[usize], count: usize) -> Vec<(usize, usize)> {
    let Some(first) = slots.first() else {
        return vec![];
    };
    let mut strip: Vec<_> = (0..count).collect();
    let from_right = match to {
        "first" | "right" => true,
        "center" | "position" => tab_slot(to, value, *first, count) < *first,
        _ => false,
    };
    let mut steps = vec![];
    let mut step = |done: usize, tab: usize| {
        let from = strip.iter().position(|other| *other == tab).unwrap();
        let next = tab_slot(to, value, from, count);
        let next = match to {
            "left" => next.max(done),
            "right" => next.min(count - 1 - done),
            _ => next,
        };
        strip.remove(from);
        strip.insert(next, tab);
        steps.push((tab, next));
    };
    let slots = slots.iter().copied();
    match from_right {
        true => slots
            .rev()
            .enumerate()
            .for_each(|(done, tab)| step(done, tab)),
        false => slots.enumerate().for_each(|(done, tab)| step(done, tab)),
    }
    steps
}

impl Workbench {
    pub(super) fn move_tab(
        &mut self,
        tab_id: &str,
        index: i64,
        column: i32,
        preserve_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // A close can race the host's last snapshot. Look up the live tab
        // before creating panes, never substitute the currently active one.
        let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == tab_id) else {
            return false;
        };
        let Some(source) = self.groups.group_of(ix) else {
            return false;
        };
        let down = self
            .settings
            .get("workbench.editor.openSideBySideDirection", "")
            == "down";
        let Some(target) = self.groups.tab_destination(column, down) else {
            return false;
        };
        let slot = usize::try_from(index).unwrap_or(usize::MAX);
        if target == source && self.groups.indices(source).get(slot) == Some(&ix) {
            return true;
        }
        let model = match self.tabs[ix].book() {
            Some(_) => self.own_index(ix),
            None => self.model_index(ix),
        };
        let sibling = model.and_then(|model| {
            self.groups
                .indices(target)
                .iter()
                .copied()
                .find(|&other| other != ix && self.own_index(other) == Some(model))
        });
        let previous = self.front_tab().map(Tab::tab_id);
        self.keep_preview(ix, cx);
        self.groups
            .move_tab(ix, target, slot, sibling, preserve_focus);
        if sibling.is_some() {
            self.discard_tab(ix, w, cx);
        }
        self.resizing = None;
        let focused = self.groups.focused();
        let active = self.groups.selected(focused).unwrap_or(NO_EDITOR);
        if target == source
            || (preserve_focus && previous == self.tabs.get(active).map(Tab::tab_id))
        {
            // The tabs vector may have shrunk while focus stayed put.
            self.active = self.entrance(active, w, cx);
            self.sync_panels();
        } else {
            let focus = w.focused(cx).filter(|_| {
                preserve_focus
                    && (self.parts.primary.contains_focused(w, cx)
                        || self.parts.secondary.contains_focused(w, cx)
                        || self.parts.panel.contains_focused(w, cx))
            });
            self.activate(active, w, cx);
            if let Some(focus) = focus {
                w.focus(&focus, cx);
            }
        }
        self.sync_moved_tabs((target == source).then_some(tab_id));
        cx.notify();
        true
    }

    // Resolve a group before moving the tab. Inserting a group before the
    // source can renumber both panes, but never changes the global tab index.
    fn move_destination(&mut self, to: &str, value: i32, w: &Window) -> Option<usize> {
        let source = self.groups.focused();
        let grid = self.groups.grid();
        let count = grid.len();
        let dir = match to {
            "first" => return Some(grid.start),
            "last" => return Some(grid.end - 1),
            // Code - OSS indexes the lower middle group at count / 2 - 1.
            "center" => return (count.is_multiple_of(2)).then(|| grid.start + count / 2 - 1),
            "position" => {
                let place = usize::try_from(value).ok()?.checked_sub(1)?;
                return grid.clone().nth(place);
            }
            "previous" if source > grid.start => return Some(source - 1),
            "next" if source + 1 < grid.end => return Some(source + 1),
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
                let target = (self.groups).toward(source, self.group_extent(w), dir, false);
                if target.is_some() {
                    return target;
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
        if let Action::Duplicate(dir) = action {
            self.duplicate_editor_group(dir, w, cx);
            return;
        }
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
                let strip = self.groups.indices(source).to_vec();
                let chosen = self.groups.in_order(&self.together(ix));
                let slots = chosen
                    .iter()
                    .filter_map(|ix| strip.iter().position(|tab| tab == ix));
                for (from, slot) in tab_steps(to, value, &slots.collect::<Vec<_>>(), strip.len()) {
                    self.groups.reorder(strip[from], slot);
                }
            }
            Action::Group(to) => {
                let Some(target) = self.move_destination(to, value, w) else {
                    return;
                };
                if self.groups.group_of(ix) != Some(target) {
                    let tabs = self.together(ix);
                    return self.put_tabs(&tabs, false, target, None, w, cx);
                }
            }
            Action::Copy(to) => {
                let mut tabs = self.together(ix);
                tabs.retain(|ix| self.can_duplicate(*ix));
                if tabs.is_empty() {
                    return;
                }
                return match self.move_destination(to, value, w) {
                    Some(target) if self.groups.group_of(ix) == Some(target) => {
                        self.focus_group_at(target, w, cx);
                    }
                    Some(target) => self.put_tabs(&tabs, true, target, None, w, cx),
                    None => {}
                };
            }
            Action::New(_) | Action::Duplicate(_) => unreachable!(),
        }
        self.activate(ix, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_requires_group_arguments_and_keeps_explicit_targets() {
        let id = "copyActiveEditor";
        assert!(handles(id));
        for args in [
            Value::Null,
            json!({"to":"left"}),
            json!({"to":"right","by":"tab"}),
        ] {
            assert!(action(id, &args).is_none());
        }
        assert!(matches!(
            action(id, &json!({"by":"group","to":"up"})),
            Some(Action::Copy("up"))
        ));
        for axis in ["Left", "Right", "Up", "Down"] {
            let command = format!("workbench.action.duplicateActiveEditorGroup{axis}");
            assert!(matches!(
                action(&command, &Value::Null),
                Some(Action::Duplicate(_))
            ));
            assert!(COMMANDS.iter().any(|&(id, _, _)| id == command));
        }
    }

    #[test]
    fn several_tabs_move_without_passing_each_other() {
        let moved = |to: &str, value: i32, slots: &[usize]| {
            let mut strip: Vec<_> = (0..6).collect();
            for (tab, slot) in tab_steps(to, value, slots, 6) {
                strip.retain(|other| *other != tab);
                strip.insert(slot, tab);
            }
            strip
        };
        assert_eq!(moved("left", 1, &[2, 3]), [0, 2, 3, 1, 4, 5]);
        assert_eq!(moved("left", 1, &[0, 1, 3]), [0, 1, 3, 2, 4, 5]);
        assert_eq!(moved("right", 1, &[1, 2]), [0, 3, 1, 2, 4, 5]);
        assert_eq!(moved("right", 2, &[1, 4, 5]), [0, 2, 3, 1, 4, 5]);
        assert_eq!(moved("first", 1, &[2, 4]), [2, 4, 0, 1, 3, 5]);
        assert_eq!(moved("last", 1, &[0, 2]), [1, 3, 4, 5, 0, 2]);
        assert_eq!(moved("position", 2, &[3, 5]), [0, 3, 5, 1, 2, 4]);
        assert_eq!(moved("position", 5, &[0, 1]), [2, 3, 4, 0, 1, 5]);
        assert_eq!(moved("left", 1, &[3]), [0, 1, 3, 2, 4, 5]);
        assert!(tab_steps("left", 1, &[], 0).is_empty());
    }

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
