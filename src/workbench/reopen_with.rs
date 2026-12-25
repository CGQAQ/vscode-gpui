//! Reopen Editor With… for one or several tabs. A list comes for each file,
//! and all of them open after the last one.
use super::*;

impl Workbench {
    pub(super) fn reopen_with(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let tabs = match self.chosen_editors(w) {
            Some(rows) => rows,
            None if self.active < self.tabs.len() => self.together(self.front_index()),
            None => vec![],
        };
        if !self.reopen_tabs(&tabs) {
            self.choose_editor(w, cx);
        }
    }

    /// False if none of them shows a file that has other editors. The first
    /// one shows in the end.
    pub(super) fn reopen_tabs(&self, tabs: &[usize]) -> bool {
        let several = tabs.len() > 1;
        let files = tabs
            .iter()
            .filter_map(|ix| self.file_to_reopen(*ix, several));
        let files: Vec<_> = files.collect();
        let any = self.host.is_some() && !files.is_empty();
        if any {
            self.send(json!({"type": "reopenEditors", "files": files}));
        }
        any
    }

    fn file_to_reopen(&self, ix: usize, several: bool) -> Option<Value> {
        let tab = self.tabs.get(ix)?;
        let (path, error) = match tab {
            Tab::Doc(_) | Tab::Linked(_) | Tab::Custom(_) => (self.text_key(ix)?, None),
            Tab::Notebook(book) | Tab::Twin(book) => (book.path.as_deref()?, None),
            Tab::Image(page) => (page.path.as_path(), Some(media::SHOWN.to_owned())),
            Tab::Unopened(page) => match page.why {
                unopened::Why::Binary | unopened::Why::Encoding => {
                    (page.path.as_path(), Some(page.why.text()))
                }
                _ => return None,
            },
            _ => return None,
        };
        let mut file = json!({"path": path});
        if let Some(error) = error {
            file["readError"] = error.into();
        }
        // It would open in the active group, or beside a locked one.
        let group = self.groups.group_of(ix)?;
        if several || group != self.groups.focused() || self.groups.locked(group) {
            file["options"] = json!({"position": group});
        }
        Some(file)
    }
}
