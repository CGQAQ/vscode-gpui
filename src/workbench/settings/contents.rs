//! How the page uses its table of contents.
use super::*;
use host::Preference;

/// What the keyboard and the pointer do with the categories.
pub(in crate::workbench) struct Contents {
    pub entries: Vec<toc::Entry>,
    /// The category that the list is limited to. Empty means all of them.
    pub category: String,
    pub scroll: UniformListScrollHandle,
    pub shown: bool,
    /// The view reports whether there is enough room.
    pub room: std::cell::Cell<bool>,
    expanded: bool,
    /// The categories that differ from the rest.
    toggled: std::collections::HashSet<String>,
}

impl Contents {
    pub fn new() -> Self {
        Self {
            entries: vec![],
            category: toc::COMMON.into(),
            scroll: UniformListScrollHandle::new(),
            shown: true,
            room: true.into(),
            expanded: false,
            toggled: Default::default(),
        }
    }

    /// Another search text starts again with all categories.
    pub fn restart(&mut self, searching: bool) {
        self.category.clear();
        self.expanded = searching;
        self.toggled.clear();
    }

    /// Limit the settings to the chosen category and count the others. Those
    /// that a search has `ordered` stay like that.
    pub fn apply(
        &mut self,
        items: &mut Vec<Preference>,
        searching: bool,
        ordered: bool,
        behavior: &Value,
    ) {
        self.entries = toc::entries(items, |id| self.expanded != self.toggled.contains(id));
        self.shown = self.room.get() && !(searching && behavior == "hide");
        if self.shown && !self.category.is_empty() {
            if items.iter().any(|item| toc::within(item, &self.category)) {
                items.retain(|item| toc::within(item, &self.category));
            } else {
                self.category.clear();
            }
        }
        if !ordered {
            let category = if self.shown { &self.category } else { "" };
            toc::sort(items, category);
        }
    }

    pub fn fold(&mut self, id: &str, open: bool) {
        if open == self.expanded {
            self.toggled.remove(id);
        } else {
            self.toggled.insert(id.to_owned());
        }
        // The choice moves out of a category that closes.
        if !open && (self.category.strip_prefix(id)).is_some_and(|rest| rest.starts_with('/')) {
            self.category = id.to_owned();
        }
    }

    fn position(&self) -> Option<usize> {
        self.entries.iter().position(|e| e.id == self.category)
    }

    pub fn reveal(&self) {
        if let Some(at) = self.position() {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    pub fn action(&self, key: &str) -> Option<Action> {
        let at = self.position();
        let entry = at.map(|at| &self.entries[at]);
        let go = |at: usize| {
            let at = at.min(self.entries.len().checked_sub(1)?);
            Some(Action::Category(self.entries[at].id.clone()))
        };
        match key {
            "up" => go(at.map_or(0, |at| at.saturating_sub(1))),
            "down" => go(at.map_or(0, |at| at + 1)),
            "home" => go(0),
            "end" => go(usize::MAX),
            "left" => {
                let entry = entry?;
                if entry.open == Some(true) {
                    return Some(Action::Fold(entry.id.clone(), false));
                }
                let before = &self.entries[..at?];
                go(before.iter().rposition(|e| e.depth < entry.depth)?)
            }
            "right" => match entry?.open? {
                true => go(at? + 1),
                false => Some(Action::Fold(entry?.id.clone(), true)),
            },
            "space" => Some(Action::Fold(entry?.id.clone(), !entry?.open?)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents() -> (Contents, Vec<Preference>) {
        let setting = |key: &str| Preference {
            key: key.into(),
            ..Default::default()
        };
        let keys = ["editor.fontSize", "editor.wordWrap", "search.mode"];
        (Contents::new(), keys.map(setting).to_vec())
    }

    #[test]
    fn a_category_limits_the_list_until_the_search_changes() {
        let (mut page, items) = contents();
        let count = |page: &mut Contents, searching, behavior: &str| {
            let mut found = items.clone();
            page.apply(&mut found, searching, false, &json!(behavior));
            found.len()
        };
        assert_eq!(count(&mut page, false, "filter"), 2);
        page.category = "features".into();
        assert_eq!(count(&mut page, false, "filter"), 1);
        page.room.set(false);
        assert_eq!(count(&mut page, false, "filter"), 3);
        assert!(!page.shown && page.category == "features");
        page.room.set(true);
        assert_eq!(count(&mut page, true, "hide"), 3);
        assert_eq!(count(&mut page, true, "filter"), 1);
        page.restart(true);
        assert_eq!(count(&mut page, true, "filter"), 3);
        assert_eq!(page.entries.len(), 5);
        page.category = "scm".into();
        assert_eq!(count(&mut page, true, "filter"), 3);
        assert!(page.category.is_empty());
    }

    #[test]
    fn keys_move_between_categories_and_open_them() {
        let (mut page, items) = contents();
        let mut press = |key: &str| {
            match page.action(key) {
                Some(Action::Category(id)) => page.category = id,
                Some(Action::Fold(id, open)) => page.fold(&id, open),
                _ => {}
            }
            page.apply(&mut items.clone(), false, false, &json!("filter"));
            page.category.clone()
        };
        assert_eq!(press("home"), "commonlyUsed");
        assert_eq!(press("down"), "editor");
        assert_eq!(press("down"), "features");
        assert_eq!(press("down"), "features");
        assert_eq!(press("up"), "editor");
        assert_eq!(press("right"), "editor");
        assert_eq!(press("right"), "editor/font");
        assert_eq!(press("left"), "editor");
        assert_eq!(press("right"), "editor/font");
        assert_eq!(press("up"), "editor");
        assert_eq!(press("left"), "editor");
        assert_eq!(press("down"), "features");
        assert_eq!(press("space"), "features");
        assert_eq!(press("end"), "features/search");
        page.fold("features", false);
        assert_eq!(page.category, "features");
        assert_eq!(page.entries.len(), 4);
    }
}
