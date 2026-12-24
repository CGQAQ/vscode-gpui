//! The button that runs a file. It has one of the commands of extensions, and
//! an arrow beside it lists them all. The one that somebody chose last there
//! stays on the button in this folder.
use super::title::visible;
use super::*;

/// The command on the button, if the arrow has more than that one.
pub(super) fn chosen<'a>(
    entry: &'a MenuEntry,
    mask: u32,
    last: Option<&str>,
) -> Option<&'a MenuEntry> {
    let commands = || {
        let shown = entry
            .children
            .iter()
            .filter(move |item| visible(item, mask));
        shown.filter(|item| item.id.is_some())
    };
    let last = commands().find(|item| last.is_some() && item.id.as_deref() == last);
    last.or_else(|| commands().next()).filter(|_| entry.split)
}

impl Workbench {
    /// The command that a button has now with its picture, and whether there
    /// is an arrow beside it.
    pub(super) fn face<'a>(
        &self,
        entry: &'a MenuEntry,
        art: TitleArt,
        mask: u32,
    ) -> (&'a MenuEntry, TitleArt, bool) {
        let Some(item) = chosen(entry, mask, self.last_run()) else {
            return (entry, art, false);
        };
        let own = title::art(item.shown(self.alt_held(), mask), &self.product_icons);
        (item, own.unwrap_or(art), true)
    }

    pub(in crate::workbench) fn last_run(&self) -> Option<&str> {
        self.contributions.last_run.as_deref()
    }

    pub(in crate::workbench) fn set_last_run(&mut self, id: Option<String>) {
        self.contributions.last_run = id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_has_the_command_that_was_chosen_last() {
        let entry = |children: Value, split: bool| -> MenuEntry {
            serde_json::from_value(json!({
                "title":"Run or Debug...", "group":"navigation", "visible":1, "split":split, "children":children
            }))
            .unwrap()
        };
        let list = json!([
            {"id":"run", "title":"Run", "group":"", "visible":1, "enabled":1},
            {"id":"debug", "title":"Debug", "group":"", "visible":1, "enabled":1},
            {"id":"other", "title":"Other", "group":"", "visible":2, "enabled":2}
        ]);
        let split = entry(list.clone(), true);
        let id = |last| chosen(&split, 1, last).and_then(|item| item.id.as_deref());
        assert_eq!(id(None), Some("run"));
        assert_eq!(id(Some("debug")), Some("debug"));
        // Not for this file.
        assert_eq!(id(Some("other")), Some("run"));
        assert!(chosen(&entry(list, false), 1, None).is_none());
        assert!(chosen(&entry(json!([]), true), 1, None).is_none());
    }
}
