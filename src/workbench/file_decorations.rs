//! File decoration providers run in the extension host. Only request open
//! tabs and the Explorer viewport with a small margin for smooth scrolling.
use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Files {
    enabled: bool,
    version: u64,
    watched: BTreeSet<PathBuf>,
    pub entries: BTreeMap<PathBuf, host::FileDecoration>,
}

impl Files {
    pub fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.entries.clear();
        self.watched.clear();
    }

    pub fn receive(&mut self, version: u64, entries: Vec<host::FileDecoration>) {
        if self.enabled && version == self.version {
            self.entries = entries
                .into_iter()
                .filter(|item| self.watched.contains(&item.path))
                .map(|item| (item.path.clone(), item))
                .collect();
        }
    }
}

impl Tab {
    pub(super) fn decoration_path(&self) -> Option<&Path> {
        match self {
            Self::Notebook(book) | Self::Twin(book) => book.path.as_deref(),
            _ => self.path(),
        }
    }
}

impl Workbench {
    pub(super) fn sync_file_decorations(&mut self, height: f32) {
        if !self.file_decorations.enabled {
            return;
        }
        let mut paths = BTreeSet::new();
        if self.side_visible(Sidebar::Explorer) {
            if !self.workspace.project.multi() && !self.workspace.project.is_empty() {
                paths.insert(self.workspace.root.clone());
            }
            if self.expanded {
                let offset = self.tree_scroll.0.borrow().base_handle.offset().y;
                let top = (-f32::from(offset) / 22.) as usize;
                let count = (height / 22.).ceil() as usize;
                let rows = self.workspace.rows();
                let start = top.min(rows.len().saturating_sub(count)).saturating_sub(16);
                paths.extend(
                    rows.iter()
                        .skip(start)
                        .take((count + 32).min(512))
                        .map(|row| row.path.clone()),
                );
            }
        }
        if let Some(path) = self.tabs.get(self.active).and_then(Tab::decoration_path) {
            paths.insert(path.to_owned());
        }
        for path in self.tabs.iter().filter_map(Tab::decoration_path) {
            if paths.len() >= 1024 {
                break;
            }
            paths.insert(path.to_owned());
        }
        let files = &mut self.file_decorations;
        if files.watched != paths {
            files.entries.retain(|path, _| paths.contains(path));
            files.watched = paths;
            files.version += 1;
            let event =
                json!({"type":"fileDecorations", "version":files.version, "paths":files.watched});
            self.send(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_are_scoped_to_watched_paths_and_provider_lifetimes() {
        let mut files = Files::default();
        files.enable(true);
        files.version = 3;
        let path = PathBuf::from("main.rs");
        files.watched.insert(path.clone());
        let entries = || {
            serde_json::from_value(json!([
                {"path":"main.rs", "badge":"M", "tooltip":"Modified"},
                {"path":"old.rs", "badge":"D"}
            ]))
            .unwrap()
        };
        files.receive(3, entries());
        files.receive(2, vec![]);
        assert_eq!(files.entries.len(), 1);
        assert_eq!(files.entries[&path].badge.as_deref(), Some("M"));
        files.enable(false);
        files.receive(3, entries());
        assert!(files.entries.is_empty());
    }
}
