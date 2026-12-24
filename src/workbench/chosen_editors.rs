//! Several editors chosen in Open Editors, and the commands that work on all
//! of them.
use super::*;
use open_editors::{Key, Row};

/// The rows chosen together with the selected one.
#[derive(Default)]
pub(super) struct Chosen {
    pub keys: Vec<Key>,
    /// Where a range starts.
    start: Option<Key>,
}

impl Chosen {
    pub fn clear(&mut self) {
        self.keys.clear();
        self.start = None;
    }

    /// Ctrl and a click take one row in or out.
    fn toggle(&mut self, key: &Key, selected: Option<&Key>) {
        if self.keys.is_empty() {
            self.keys
                .extend(selected.filter(|other| *other != key).cloned());
            self.keys.push(key.clone());
        } else if let Some(at) = self.keys.iter().position(|other| other == key) {
            self.keys.remove(at);
        } else {
            self.keys.push(key.clone());
        }
        self.start = Some(key.clone());
    }

    /// Shift and a click take every row between this one and the first.
    fn extend(&mut self, key: &Key, selected: Option<&Key>, rows: &[Key]) {
        let start = self.start.as_ref().or(selected).unwrap_or(key).clone();
        let at = |key: &Key| rows.iter().position(|row| row == key);
        let (Some(a), Some(b)) = (at(&start), at(key)) else {
            return;
        };
        self.keys = rows[a.min(b)..=a.max(b)].to_vec();
        self.start = Some(start);
    }
}

impl Workbench {
    pub(super) fn choose_editor_row(
        &mut self,
        key: &Key,
        range: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows: Vec<_> = (self.open_editor_rows().into_iter())
            .map(|row| self.row_key(row))
            .collect();
        let list = &mut self.open_editors;
        let selected = list.selected.as_ref();
        if range {
            list.chosen.extend(key, selected, &rows);
        } else {
            list.chosen.toggle(key, selected);
        }
        list.selected = Some(key.clone());
        w.focus(&self.open_editors.focus, cx);
        cx.notify();
    }

    pub(super) fn choose_all_editors(&mut self, cx: &mut Context<Self>) {
        self.open_editors.chosen.keys = (self.open_editor_rows().into_iter())
            .map(|row| self.row_key(row))
            .collect();
        cx.notify();
    }

    /// The editors that a command is about while the list has the keyboard.
    /// A row outside of the chosen ones counts alone.
    pub(super) fn chosen_editors(&self, w: &Window) -> Option<Vec<usize>> {
        let list = &self.open_editors;
        if !list.focus.is_focused(w) {
            return None;
        }
        let selected = list.selected.as_ref()?;
        let tab = |row: Row| match row {
            Row::Editor { ix, .. } => Some(ix),
            Row::Group(_) => None,
        };
        let chosen = &list.chosen.keys;
        let rows = self.open_editor_rows().into_iter();
        let editors: Vec<_> = if chosen.contains(selected) {
            rows.filter(|row| chosen.contains(&self.row_key(*row)))
                .filter_map(tab)
                .collect()
        } else {
            rows.filter(|row| self.row_key(*row) == *selected)
                .filter_map(tab)
                .collect()
        };
        (!editors.is_empty()).then_some(editors)
    }

    /// Run a command for the chosen editors. False leaves it to the active
    /// editor.
    pub(super) fn chosen_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(id, "save" | "revert" | "close" | saving::commands::RAW) {
            return false;
        }
        let Some(editors) = self.chosen_editors(w) else {
            return false;
        };
        match id {
            "save" => self.save_tabs(editors, true, w, cx),
            "revert" => self.revert_tabs(editors, w, cx),
            "close" => self.close_all(&editors, &[], w, cx),
            _ => {
                for ix in editors {
                    let ix = self.groups.text_tab(ix);
                    if self.tabs[ix].dirty() && self.tabs[ix].path().is_some() {
                        self.request_save(ix, saving::Reason::Raw, w, cx);
                    }
                }
            }
        }
        true
    }

    /// The menu of several chosen editors.
    pub(super) fn chosen_menu(&self, editors: &[usize]) -> NativeMenu {
        let item = |menu: NativeMenu, title: &'static str, id| menu.menu(title, Box::new(Cmd(id)));
        let files = editors.iter().filter(|ix| self.tabs[**ix].path().is_some());
        let files = files.count();
        let mut menu = NativeMenu::new();
        if files > 0 {
            menu = item(menu, "Copy Path", file_commands::COPY_PATH);
            menu = item(menu, "Copy Relative Path", file_commands::COPY_RELATIVE).separator();
        }
        if editors.iter().any(|ix| self.has_changes(*ix)) {
            menu = item(menu, "Save", "save");
            if files > 0 {
                menu = item(menu, "Revert File", "revert");
            }
            menu = menu.separator();
        }
        if editors.len() == 2 && editors.iter().all(|ix| self.can_compare(*ix)) {
            menu = item(menu, "Compare Selected", file_commands::COMPARE_BOTH).separator();
        }
        item(menu, "Close", "close")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_with_modifier_keys_choose_rows() {
        let row = |name: &str| Key::Editor(name.into());
        let rows = ["a", "b", "c", "d"].map(row);
        let mut chosen = Chosen::default();
        chosen.toggle(&rows[2], Some(&rows[0]));
        assert_eq!(chosen.keys, [row("a"), row("c")]);
        chosen.toggle(&rows[0], Some(&rows[2]));
        assert_eq!(chosen.keys, [row("c")]);
        chosen.extend(&rows[2], Some(&rows[0]), &rows);
        assert_eq!(chosen.keys, rows[..3]);
        // The range turns around its first row.
        chosen.clear();
        chosen.extend(&rows[3], Some(&rows[1]), &rows);
        chosen.extend(&rows[0], Some(&rows[3]), &rows);
        assert_eq!(chosen.keys, rows[..2]);
    }
}
