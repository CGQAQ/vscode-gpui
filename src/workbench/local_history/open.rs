//! Entries in editors: beside the file, beside another entry or alone.
use super::*;
use crate::{theme::Palette, workbench::parts::ByKey};
use gpui::{Div, div, prelude::*, px, rgb};

const SCHEME: &str = "code-gpui-history:";

/// The entry that an editor shows.
pub(in crate::workbench) struct Shown {
    pub entry: Entry,
    pub format: String,
    /// The file has the same text.
    pub current: bool,
}

/// What to show an entry with.
pub(in crate::workbench) enum With {
    File,
    /// The entry before it.
    Previous,
    /// Another entry, on the left.
    Entry(Box<Entry>),
    Nothing,
}

/// Neither the file service nor extensions can read this address.
pub(in crate::workbench) fn uri(entry: &Entry) -> Result<String> {
    let file = crate::address::with(SCHEME, &entry.path);
    let file = file.context("Cannot show this file path.")?;
    Ok(format!("{file}?{}", entry.id()))
}

pub(in crate::workbench) fn is_entry(uri: &str) -> bool {
    uri.starts_with(SCHEME)
}

pub(in crate::workbench) fn plain(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.replace("\r\n", "\n")
}

impl Entry {
    fn titled(&self) -> String {
        format!("{} ({} • {})", name(&self.path), self.label(), self.date())
    }
}

impl Store {
    pub(in crate::workbench) fn shown(&self, entry: &Entry, saved: &str) -> Shown {
        Shown {
            format: self.format(entry, saved),
            entry: entry.clone(),
            current: false,
        }
    }
}

/// What was read, in the background.
struct Loaded {
    shown: Shown,
    /// The entry on the left and the file or entry on the right.
    sides: Option<(Entry, Option<Entry>)>,
    text: String,
    prepared: Option<diff::Prepared>,
}

fn load(
    store: &Store,
    entry: Entry,
    with: With,
    open: Option<String>,
    rules: diff::Rules,
) -> Result<Loaded> {
    let saved = store.contents(&entry)?;
    let shown = store.shown(&entry, &saved);
    let other = match with {
        With::File => {
            let file = match open {
                Some(text) => Some(text),
                None => store.current(&entry.path)?,
            };
            // Without a file there is only the entry.
            let Some(file) = file.map(|text| plain(&text)) else {
                return Ok(Loaded {
                    shown,
                    sides: None,
                    text: saved,
                    prepared: None,
                });
            };
            let old = plain(&saved);
            return Ok(Loaded {
                shown: Shown {
                    current: old == file,
                    ..shown
                },
                sides: Some((entry, None)),
                text: String::new(),
                prepared: Some(diff::Prepared::with(old, file, rules)),
            });
        }
        With::Previous => {
            let entries = store.entries(&entry.path)?;
            let mut older = entries.into_iter().skip_while(|row| !row.same(&entry));
            older.nth(1)
        }
        With::Entry(other) => Some(*other),
        With::Nothing => None,
    };
    let Some(other) = other else {
        return Ok(Loaded {
            shown,
            sides: None,
            text: saved,
            prepared: None,
        });
    };
    let before = plain(&store.contents(&other)?);
    Ok(Loaded {
        shown,
        sides: Some((other, Some(entry))),
        text: String::new(),
        prepared: Some(diff::Prepared::with(before, plain(&saved), rules)),
    })
}

impl Workbench {
    /// The entry in the active editor.
    pub(in crate::workbench) fn shown_history(&self) -> Option<&Rc<Shown>> {
        match self.front_tab()? {
            Tab::Diff(diff, _) => diff.history.as_ref(),
            Tab::Virtual(doc) => doc.history.as_ref(),
            _ => None,
        }
    }

    pub(in crate::workbench) fn open_history(
        &mut self,
        entry: Entry,
        with: With,
        aside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let other = match &with {
            With::Entry(other) => Some(other.as_ref()),
            _ => None,
        };
        if !self.history_visible(&entry) || other.is_some_and(|e| !self.history_visible(e)) {
            let text = "Local history does not keep this file.";
            return self.message("info", text, cx);
        }
        let store = match self.history_for(&entry.path) {
            Ok(store) => store,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        let open = self
            .index(&entry.path)
            .and_then(|ix| self.tabs[ix].doc())
            .map(|doc| doc.text.to_string());
        let revision = self.folder_changes.revision;
        let active = self.tabs.get(self.active).map(Tab::tab_id);
        let rules = self.diff_rules(&entry.path);
        let task = cx.background_spawn(async move { load(&store, entry, with, open, rules) });
        self.local_history.opening = Some(cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.history_store().is_err() || revision != app.folder_changes.revision {
                    return;
                }
                let moved = app.tabs.get(app.active).map(Tab::tab_id) != active;
                let placement = host::Placement {
                    background: moved && !aside,
                    preserve_focus: aside,
                    ..Default::default()
                };
                let shown = result.and_then(|loaded| {
                    app.show_history(loaded, placement, w, cx)?;
                    Ok(())
                });
                if let Err(err) = shown {
                    app.message("warn", format!("Cannot show local history. {err}"), cx);
                }
                // Opening an editor can move the keyboard out of the list.
                if aside && app.picker.is_some() {
                    let query = app.query.focus_handle(cx);
                    w.focus(&query, cx);
                }
            });
        }));
    }

    fn show_history(
        &mut self,
        loaded: Loaded,
        mut placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let path = loaded.shown.entry.path.clone();
        let shown = Rc::new(loaded.shown);
        let (Some((left, right)), Some(prepared)) = (loaded.sides, loaded.prepared) else {
            let uri = uri(&shown.entry)?;
            let language = match self.index(&path).and_then(|ix| self.tabs[ix].doc()) {
                Some(doc) => doc.language().to_owned(),
                None => document::language(&path).to_owned(),
            };
            placement.preview = Some(true);
            self.virtual_document(
                host::VirtualDocument {
                    draft: None,
                    draft_history: None,
                    crlf: None,
                    debug_session: None,
                    debug_context: None,
                    writable: false,
                    request_id: None,
                    label: host::VirtualLabel {
                        model: 0,
                        uri: uri.clone(),
                        title: shown.entry.titled(),
                        resource_label: Some(workspace::full_label(&path)),
                        description: None,
                    },
                    language_id: language,
                    text: plain(&loaded.text),
                    version: 0,
                    anchor: None,
                    active_position: None,
                    placement,
                },
                w,
                cx,
            );
            for tab in &mut self.tabs {
                if let Tab::Virtual(doc) = tab
                    && doc.uri == uri
                {
                    doc.history = Some(shown.clone());
                }
            }
            return Ok(());
        };
        let (modified, title) = match &right {
            Some(right) => (uri(right)?, right.titled()),
            None => (
                crate::address::of(&path).context("Cannot show this file path.")?,
                name(&path),
            ),
        };
        let title = format!("{} ↔ {title}", left.titled());
        let mut editor = diff::DiffEditor::new(title, uri(&left)?, modified, prepared);
        if right.is_none() {
            let doc = self.index(&path).and_then(|ix| self.tabs[ix].doc());
            editor.encoding = doc.map(|doc| doc.format()).unwrap_or_default();
        }
        editor.timeline_path = Some(path);
        editor.history = Some(shown);
        self.show_diff(editor, placement, w, cx);
        Ok(())
    }

    /// Close the editors of entries that are gone or restored.
    pub(super) fn close_entries(
        &mut self,
        entries: &[Entry],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gone = entries.iter().filter_map(|entry| uri(entry).ok());
        let gone = gone.collect::<std::collections::HashSet<_>>();
        for ix in (0..self.tabs.len()).rev() {
            let close = match &self.tabs[ix] {
                Tab::Diff(diff, _) => {
                    gone.contains(&diff.original) || gone.contains(&diff.modified)
                }
                Tab::Virtual(doc) => gone.contains(&doc.uri),
                _ => false,
            };
            if close {
                self.remove(ix, w, cx);
            }
        }
    }

    pub(in crate::workbench) fn ask_restore(
        &mut self,
        entry: Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = entry.path.clone();
        let again = entry.clone();
        if self.loads_then(&path, store::MAX_BYTES as u64, w, cx, move |app, w, cx| {
            app.ask_restore(again, w, cx);
        }) {
            return;
        }
        let review = self
            .restore_ready(&entry, cx)
            .and_then(|store| store.review(entry));
        let review = match review {
            Ok((review, _, _)) => review,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        let edited = self
            .tabs
            .iter()
            .any(|tab| tab.path() == Some(&path) && tab.dirty());
        if review.unchanged && !edited {
            return self.message("info", "This entry already matches the file on disk.", cx);
        }
        let ask = w.ask(
            PromptLevel::Warning,
            &format!("Do you want to restore the contents of '{}'?", name(&path)),
            Some("Restoring will discard any unsaved changes."),
            &["Cancel", "Restore"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(ask.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let restored = match crate::remote::is(&path) {
                    true => app.commit_restore_there(review, w, cx),
                    false => app.commit_restore(&review, w, cx),
                };
                if let Err(err) = restored {
                    app.restore_failed(&path, &err, cx);
                }
            });
        })
        .detach();
    }

    fn restore_failed(&mut self, path: &Path, err: &anyhow::Error, cx: &mut Context<Self>) {
        let text = format!("Unable to restore '{}'. {err}", name(path));
        self.message("warn", text, cx);
    }

    fn restore_agreed(&self, review: &Review, cx: &gpui::App) -> Result<Store> {
        ensure!(
            self.history_size_allowed(&review.entry.path, review.current_size()),
            "The current file exceeds your local history limit. Increase the limit before restoring."
        );
        self.restore_ready(&review.entry, cx)
    }

    fn commit_restore(
        &mut self,
        review: &Review,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let store = self.restore_agreed(review, cx)?;
        let saved = store.restore(review)?;
        self.did_restore(&review.entry, &store, saved, true, w, cx);
        Ok(())
    }

    /// The same for a file of another computer. Saves that are on their way come
    /// first, and what somebody types meanwhile stays.
    fn commit_restore_there(
        &mut self,
        review: Review,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let store = self.restore_agreed(&review, cx)?;
        let path = review.entry.path.clone();
        self.cancel_save(&path);
        let version = |app: &Self, path: &Path| {
            let ix = app.index(path)?;
            Some(app.tabs[ix].doc()?.version)
        };
        let before = version(self, &path);
        let (over, earlier) = self.queue_save(&path);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(earlier) = earlier {
                let _ = earlier.recv().await;
            }
            let restore = cx.background_spawn(async move {
                let saved = store.restore_there(&review).await;
                (store, review.entry, saved)
            });
            let (store, entry, saved) = restore.await;
            let _ = this.update_here(cx, |app, w, cx| match saved {
                Ok(saved) => {
                    let same = version(app, &entry.path) == before;
                    app.did_restore(&entry, &store, saved, same, w, cx);
                }
                Err(err) => app.restore_failed(&entry.path, &err, cx),
            });
            drop(over);
        })
        .detach();
        Ok(())
    }

    fn did_restore(
        &mut self,
        entry: &Entry,
        store: &Store,
        saved: document::FileContents,
        reloads: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = &entry.path;
        if let Err(err) = store.record(path, &[(Event::Restored, saved.original.as_ref())]) {
            self.log(format!("Could not add local history entry. {err}"));
        }
        self.history_changed();
        self.workspace.refresh();
        self.workspace.reveal(path);
        if let Some(ix) = self.index(path).filter(|_| reloads) {
            self.cancel_save(path);
            self.reload_encoded(ix, saved, w, cx);
        }
        self.open_file_as(
            path,
            None,
            false,
            host::Placement {
                preview: Some(false),
                ..Default::default()
            },
            w,
            cx,
        );
        self.close_entries(std::slice::from_ref(entry), w, cx);
        self.refresh_git(cx);
        self.message(
            "info",
            format!("Restored {} from local history.", name(path)),
            cx,
        );
    }

    fn restore_ready(&self, entry: &Entry, cx: &gpui::App) -> Result<Store> {
        let path = &entry.path;
        let store = self.history_for(path)?;
        ensure!(
            self.history_visible(entry),
            "Local history is disabled for this file."
        );
        ensure!(
            !self.folder_changes.pending
                && !self.explorer.busy()
                && !self.search.applying
                && !self.changing_files(),
            "Finish pending file operations before restoring."
        );
        ensure!(
            self.notebook_index(path).is_none(),
            "Close the notebook before restoring."
        );
        for tab in self.tabs.iter().filter(|tab| tab.path() == Some(path)) {
            let stable = matches!(tab, Tab::Doc(_) | Tab::Linked(_))
                && tab.editor().is_some_and(|editor| {
                    let state = editor.read(cx);
                    !state.is_composing()
                        && self
                            .index(path)
                            .and_then(|ix| self.tabs[ix].doc())
                            .is_some_and(|doc| doc.text == state.value())
                });
            ensure!(
                stable,
                "Close the other editors of this file before restoring."
            );
        }
        Ok(store)
    }
}

/// The line over an entry, with the button that restores it.
pub(in crate::workbench) fn bar(
    shown: &Shown,
    key: usize,
    colors: Palette,
    app: Option<&Workbench>,
    cx: &mut Context<Workbench>,
) -> Div {
    let text = format!(
        "{} · {} · {}",
        shown.entry.date(),
        shown.entry.label(),
        shown.format
    );
    let bar = div()
        .flex()
        .items_center()
        .h(px(32.))
        .flex_shrink_0()
        .px(px(12.))
        .gap(px(8.))
        .text_size(px(12.))
        .border_b_1()
        .border_color(rgb(colors.border))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .text_color(rgb(colors.dim))
                .child(text),
        );
    if shown.current {
        return bar.child("Current version");
    }
    let entry = shown.entry.clone();
    bar.child(
        div()
            .id(("restore-history", key))
            .role(gpui::Role::Button)
            .aria_label("Restore…")
            .flex()
            .items_center()
            .h(px(22.))
            .px(px(6.))
            .flex_shrink_0()
            .cursor_pointer()
            .rounded(px(3.))
            .text_color(rgb(colors.link))
            .hover(move |s| s.hovered(colors))
            .child("Restore…")
            .on_click(cx.listener(move |app, _, w, cx| app.ask_restore(entry.clone(), w, cx)))
            .by_key_in(app, cx),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_tell_entries_apart_but_not_from_the_file_service() {
        let path = std::env::temp_dir().join("a b.txt");
        let entry = Entry::sample(&path, 1_000);
        let first = uri(&entry).unwrap();
        assert!(is_entry(&first) && first.contains("a%20b.txt?1000-"));
        assert_ne!(first, uri(&Entry::sample(&path, 1_001)).unwrap());
        assert_eq!(plain("\u{feff}a\r\nb"), "a\nb");
    }
}
