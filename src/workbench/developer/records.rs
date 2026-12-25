//! Developer: Log Storage Database Contents and Log Working Copies. Both write
//! to the log of the window.
use super::*;
use host::StoredKeys;

/// Files in which the app itself keeps something for a profile.
fn own_files(dir: &Path) -> Vec<(String, u64)> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<_> = entries
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let known = entry.metadata().ok()?;
            (known.is_file() && name.ends_with(".json")).then_some((name, known.len()))
        })
        .collect();
    files.sort();
    files
}

fn storage(items: &[StoredKeys], shared: bool) -> Vec<String> {
    let mut lines = vec![];
    for item in items.iter().filter(|item| item.shared == shared) {
        lines.push(format!(
            "{} ({} bytes, {})",
            item.id,
            item.bytes,
            crate::remote::label(&item.path)
        ));
        let keys = item.keys.iter();
        lines.extend(keys.map(|(key, size)| format!("    {key}: {size} characters")));
    }
    if lines.is_empty() {
        lines.push("<none>".into());
    }
    lines
}

#[derive(Debug, PartialEq)]
struct Copy {
    name: String,
    kind: &'static str,
    dirty: bool,
}

fn copies(title: &str, copies: &[Copy]) -> Vec<String> {
    let mut lines = vec![format!("[{title}]")];
    lines.extend(copies.iter().map(|copy| {
        let dot = if copy.dirty { "● " } else { "" };
        format!("{dot}{} (typeId: {})", copy.name, copy.kind)
    }));
    if copies.is_empty() {
        lines.push("<none>".into());
    }
    lines
}

impl Workbench {
    pub(super) fn log_storage(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut lines = vec!["[Storage of the profile]".to_owned()];
        match settings::profile() {
            Ok(dir) => {
                lines.push(dir.display().to_string());
                let files = own_files(&dir);
                lines.extend(
                    files
                        .iter()
                        .map(|(name, len)| format!("    {name}: {len} bytes")),
                );
            }
            Err(error) => lines.push(format!("{error:#}")),
        }
        self.log(lines.join("\n"));
        if self.host.is_some() {
            self.send(json!({"type":"storedKeys"}));
        } else {
            self.log("The extension host is not running, so extensions are not listed.".into());
        }
        self.choose_output(None, true, w, cx);
    }

    pub(in crate::workbench) fn receive_stored_keys(
        &mut self,
        items: Vec<StoredKeys>,
        cx: &mut Context<Self>,
    ) {
        let mut lines = vec!["[Storage of extensions, all windows]".to_owned()];
        lines.extend(storage(&items, true));
        lines.push("[Storage of extensions, this workspace]".into());
        lines.extend(storage(&items, false));
        lines.push("Values can be private and are not listed.".into());
        self.log(lines.join("\n"));
        cx.notify();
    }

    fn working_copies(&self) -> Vec<Copy> {
        let mut seen = std::collections::BTreeSet::new();
        let copy = |tab: &Tab| {
            let (name, kind) = match tab {
                Tab::Doc(doc) => match &doc.path {
                    Some(path) => (path.display().to_string(), "files"),
                    None => (tab.title().to_owned(), "untitled"),
                },
                Tab::Virtual(doc) if doc.writable => (doc.uri.clone(), "provider"),
                Tab::Notebook(book) => match &book.path {
                    Some(path) => (path.display().to_string(), "notebook"),
                    None => (tab.title().to_owned(), "notebook"),
                },
                _ => return None,
            };
            Some(Copy {
                name,
                kind,
                dirty: tab.dirty(),
            })
        };
        (self.tabs.iter().filter_map(copy))
            .filter(|copy| seen.insert(copy.name.clone()))
            .collect()
    }

    pub(super) fn log_working_copies(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let open = self.working_copies();
        let backups: Vec<_> = (self.session.iter())
            .flat_map(|store| store.backups())
            .map(|(name, kind)| Copy {
                name,
                kind,
                dirty: false,
            })
            .collect();
        let mut lines = copies("Working Copies", &open);
        lines.extend(copies("Backups", &backups));
        self.log(lines.join("\n"));
        self.choose_output(None, true, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_have_a_dot_while_they_have_changes() {
        let copy = |name: &str, dirty| Copy {
            name: name.into(),
            kind: "files",
            dirty,
        };
        assert_eq!(
            copies("Working Copies", &[copy("a", true), copy("b", false)]),
            [
                "[Working Copies]",
                "● a (typeId: files)",
                "b (typeId: files)"
            ]
        );
        assert_eq!(copies("Backups", &[]), ["[Backups]", "<none>"]);
    }

    #[test]
    fn storage_lists_names_and_sizes_for_one_place() {
        let item = |id: &str, shared| StoredKeys {
            id: id.into(),
            shared,
            path: "state.json".into(),
            bytes: 12,
            keys: vec![("token".into(), 9)],
        };
        let items = [item("a.b", true), item("c.d", false)];
        assert_eq!(
            storage(&items, false),
            ["c.d (12 bytes, state.json)", "    token: 9 characters"]
        );
        assert_eq!(storage(&[], true), ["<none>"]);
    }

    #[test]
    fn only_data_files_of_the_profile_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.json"), "{}").unwrap();
        std::fs::write(dir.path().join("a.json"), "{ }").unwrap();
        std::fs::write(dir.path().join("log.txt"), "x").unwrap();
        std::fs::create_dir(dir.path().join("c.json")).unwrap();
        let files = own_files(dir.path());
        assert_eq!(files, [("a.json".into(), 3), ("b.json".into(), 2)]);
    }
}
