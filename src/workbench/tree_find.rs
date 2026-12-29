//! The search field above a tree. The tree keeps its rows and marks the
//! matches, or shows nothing else. Explorer and Outline have their own search,
//! all others share one.
use super::*;
use crate::workbench::locale::Hint;
use debug::values::Pane;
use explorer::sections::Section;
use gpui::App;
use list_commands::List;

mod query;
mod search;
pub(super) use query::{Names, Query, fold, kept};
pub(super) use search::{Searches, supports};

pub(super) const FIND: &str = "list.find";
pub(super) const CLOSE: &str = "list.closeFind";
pub(super) const MODE: &str = "list.toggleFindMode";
pub(super) const MATCH: &str = "list.toggleFindMatchType";
pub(super) const TYPE: &str = "list.triggerTypeNavigation";

/// Commands for keys and buttons, which the command palette leaves out.
pub(super) fn handles(id: &str) -> bool {
    matches!(id, FIND | CLOSE | MODE | MATCH | TYPE)
}

/// Whether `step` knows the key.
pub(super) fn moves(key: &str) -> bool {
    matches!(key, "up" | "down" | "home" | "end" | "pageup" | "pagedown")
}

/// The row that a key goes to. The keyboard passes over all rows but these
/// stops, unless there is at most one.
pub(super) fn step(
    stops: Vec<usize>,
    count: usize,
    current: Option<usize>,
    key: &str,
) -> Option<usize> {
    const PAGE: usize = 10;
    let rows = match stops.len() {
        0 | 1 => (0..count).collect(),
        _ => stops,
    };
    let (first, last) = (*rows.first()?, *rows.last()?);
    let Some(at) = current else {
        return Some(if key == "end" { last } else { first });
    };
    let below = rows.partition_point(|row| *row <= at);
    let above = rows.partition_point(|row| *row < at);
    let up = |count: usize| above.checked_sub(count).map_or(first, |ix| rows[ix]);
    let down = |count: usize| rows.get(below + count - 1).copied().unwrap_or(last);
    Some(match key {
        "up" => up(1),
        "down" => down(1),
        "pageup" => up(PAGE),
        "pagedown" => down(PAGE),
        "home" => first,
        _ => last,
    })
}

impl Workbench {
    /// Whether the letters of a search may be spread out. The setting counts
    /// until a button changes it.
    pub(super) fn finds_fuzzy(&self, chosen: Option<bool>) -> bool {
        let setting = "workbench.list.defaultFindMatchType";
        chosen.unwrap_or_else(|| self.settings.get(setting, "") != "contiguous")
    }

    /// Whether a search shows nothing but its matches.
    pub(super) fn hides_rest(&self, chosen: Option<bool>) -> bool {
        let setting = "workbench.list.defaultFindMode";
        chosen.unwrap_or_else(|| self.settings.get(setting, "") == "filter")
    }

    /// Whether letters go to a row without a command in front of them.
    pub(super) fn types_freely(&self) -> bool {
        self.settings.get("workbench.list.typeNavigationMode", "") != "trigger"
    }

    /// Runs in the tree that has the keyboard.
    pub(super) fn find_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused_tree_field(w, cx);
        if let Some(list) = self.focused_list(w).or(field) {
            self.find_in(list, id, w, cx);
        }
    }

    pub(super) fn find_in(&mut self, list: List, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match (list, id) {
            (List::Files, TYPE) => self.explorer.typed.arm(),
            (List::Outline, TYPE) => self.outline.typed.arm(),
            (List::Editors, TYPE) => self.open_editors.typed.arm(),
            (_, TYPE) => self.arm_typing(list),
            (List::Files, _) => self.find_in_files_tree(id, w, cx),
            (List::Outline, _) if self.section_open(Section::Outline) => {
                self.outline_command(id, w, cx)
            }
            (List::Outline, _) => {}
            _ => self.find_in_tree(list, id, w, cx),
        }
        if matches!(id, FIND | MODE)
            && let Some(field) = self.field_of(list).cloned()
        {
            let hint = match self.search_modes(list).0 {
                true => "Type to filter",
                false => "Type to search",
            };
            field.update(cx, |field, cx| field.change_hint(hint, w, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stop_at_matches_only() {
        let go = |stops: &[usize], at, key| step(stops.to_vec(), 9, at, key);
        assert_eq!(go(&[], Some(3), "down"), Some(4));
        assert_eq!(go(&[5], Some(3), "down"), Some(4));
        let stops = [1, 4, 7];
        for (at, key, to) in [
            (4, "down", 7),
            (4, "up", 1),
            (5, "up", 4),
            (2, "down", 4),
            (7, "down", 7),
            (1, "up", 1),
            (4, "home", 1),
            (4, "end", 7),
            (1, "pagedown", 7),
            (7, "pageup", 1),
        ] {
            assert_eq!(go(&stops, Some(at), key), Some(to), "{at} {key}");
        }
        assert_eq!(go(&stops, None, "down"), Some(1));
        assert_eq!(go(&stops, None, "end"), Some(7));
        assert_eq!(step(vec![], 0, None, "down"), None);
    }
}
