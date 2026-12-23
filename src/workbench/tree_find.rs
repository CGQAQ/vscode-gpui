//! The search field above a tree: the files in Explorer, or the Outline. The
//! tree keeps its rows and marks the matches, or shows nothing else.
use super::*;
use explorer::sections::Section;

pub(super) const FIND: &str = "list.find";
pub(super) const CLOSE: &str = "list.closeFind";
pub(super) const MODE: &str = "list.toggleFindMode";
pub(super) const MATCH: &str = "list.toggleFindMatchType";
pub(super) const TYPE: &str = "list.triggerTypeNavigation";

/// Commands for keys and buttons, which the command palette leaves out.
pub(super) fn handles(id: &str) -> bool {
    matches!(id, FIND | CLOSE | MODE | MATCH | TYPE)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
    Files,
    Outline,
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

    /// Whether letters go to a row without a command in front of them.
    pub(super) fn types_freely(&self) -> bool {
        self.settings.get("workbench.list.typeNavigationMode", "") != "trigger"
    }

    /// Runs in the tree that has the keyboard.
    pub(super) fn find_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let focused = |tree: &FocusHandle, input: &Entity<InputState>| {
            tree.is_focused(w) || input.focus_handle(cx).is_focused(w)
        };
        let place = if focused(&self.explorer.focus, &self.explorer.find.input) {
            Place::Files
        } else if focused(&self.outline.focus, &self.outline.find.input) {
            Place::Outline
        } else {
            if id == TYPE && self.open_editors.focus.is_focused(w) {
                self.open_editors.typed.arm();
            }
            return;
        };
        self.find_in(place, id, w, cx);
    }

    pub(super) fn find_in(
        &mut self,
        place: Place,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (place, id) {
            (Place::Files, TYPE) => self.explorer.typed.arm(),
            (Place::Outline, TYPE) => self.outline.typed.arm(),
            (Place::Files, _) => self.find_in_files_tree(id, w, cx),
            (Place::Outline, _) if self.section_open(Section::Outline) => {
                self.outline_command(id, w, cx)
            }
            _ => {}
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
