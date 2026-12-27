//! Commands for the file in the editor and for all open files.
use super::*;
use flow::{Flow, Step, Stop};
use std::collections::BTreeSet;

/// What the menu of a row runs for its file or folder.
pub(in crate::workbench) const ROW_HEAD: &str = "codeGPUI.git.openRowHead";
pub(in crate::workbench) const ROW_IGNORE: &str = "codeGPUI.git.ignoreRow";

/// Show the selected file in Explorer, or where the system shows files.
pub(in crate::workbench) const REVEAL: &str = "git.revealInExplorer";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    OpenChange,
    OpenFile,
    OpenHead,
    Rename,
    Delete,
    Ignore,
}

pub(super) fn reveals(id: &str) -> bool {
    id == REVEAL || id.starts_with("git.revealFileInOS.")
}

fn parse(id: &str) -> Option<Act> {
    Some(match id {
        "git.openChange" => Act::OpenChange,
        "git.openFile" | "git.openFile2" => Act::OpenFile,
        "git.openHEADFile" => Act::OpenHead,
        "git.rename" => Act::Rename,
        "git.delete" => Act::Delete,
        "git.ignore" => Act::Ignore,
        _ => return None,
    })
}

pub(super) fn handles(id: &str) -> bool {
    parse(id).is_some()
        || matches!(
            id,
            "git.openAllChanges"
                | "git.closeAllDiffEditors"
                | "git.closeAllUnmodifiedEditors"
                | "git.refresh"
                | "git.showOutput"
        )
}

/// A file in the way a list of ignored files names it.
fn pattern(relative: &Path) -> String {
    let name = relative.to_string_lossy();
    #[cfg(windows)]
    let name = name.replace('\\', "/");
    let mut pattern = String::new();
    for (ix, letter) in name.char_indices() {
        let is_sign = matches!(letter, '[' | '*' | '?' | '\\');
        if is_sign || ix == 0 && matches!(letter, '#' | '!') {
            pattern.push('\\');
        }
        pattern.push(letter);
    }
    pattern
}

/// The list with one more line at its end.
fn with_line(list: &str, line: &str) -> String {
    let last = list.rsplit('\n').next().unwrap_or_default();
    if last.trim().is_empty() {
        format!("{}{line}\n", &list[..list.len() - last.len()])
    } else {
        format!("{list}\n{line}\n")
    }
}

impl Workbench {
    pub(super) fn reveal_changed_file(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(changes::Key::File(_, path)) = self.changes.selected.clone() else {
            return self.message("info", "Select a changed file in Source Control first.", cx);
        };
        let id = match id {
            REVEAL => file_commands::SHOW,
            _ => file_commands::REVEAL,
        };
        self.file_command(id, Some(path), w, cx);
    }
}

impl Flow {
    async fn rename(&mut self, path: PathBuf) -> Step {
        let top = self.git(|git| Ok(git.top().to_owned())).await?;
        let Ok(old) = path.strip_prefix(&top) else {
            return Stop::warn("The file is not in this repository.");
        };
        let old = ground::part(&top, old);
        let units = |text: &str| text.encode_utf16().count();
        let selection = [units(&old) - units(&name(&path)), units(&old)];
        let prompt = "New path from the folder of the repository";
        let new = self.input_from(prompt, String::new(), old.clone(), Some(selection), None);
        let new = new.await?.trim().to_owned();
        if new.is_empty() || new == old {
            return Ok(());
        }
        let new = ground::typed(&top, &new);
        let (from, to) = (path.clone(), new.clone());
        self.wrote_files = true;
        self.git(move |git| git.rename(&from, &to)).await?;
        self.app(|app, w, cx| {
            // The tab stays where it is, with what is not saved yet.
            app.remap_entry(&path, Some(&new), w, cx);
            app.open_file(&new, None, w, cx);
        })
    }

    async fn delete_file(&mut self, path: PathBuf) -> Step {
        if self.changes()?.iter().any(|change| change.path == path) {
            return Stop::info(
                "Git: Delete can only be performed on committed files without uncommitted changes.",
            );
        }
        self.wrote_files = true;
        let gone = path.clone();
        self.git(move |git| git.remove(&[gone])).await?;
        self.app(|app, w, cx| app.remap_entry(&path, None, w, cx))
    }

    pub(super) async fn ignore(&mut self, path: PathBuf) -> Step {
        let top = self.git(|git| Ok(git.top().to_owned())).await?;
        let Ok(relative) = path.strip_prefix(&top) else {
            return Stop::warn("The file is not in this repository.");
        };
        let line = pattern(relative);
        let list = top.join(".gitignore");
        let new = list.clone();
        let made = self.background(async move { ground::files::create(&new, b"") });
        match made.await {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                let text = format!("Could not change .gitignore. {error:#}");
                return Err(Stop::Say("error", text));
            }
            _ => {}
        }
        self.with_file(&list, |app, w, cx| app.add_line(&list, &line, w, cx))
            .await?
    }

    /// Close what Git has nothing to say about, in all folders.
    async fn close_unmodified(&mut self) -> Step {
        let roots = self.app(|app, _, _| app.known_roots())?;
        let load = self.background(async move {
            let mut changed = BTreeSet::new();
            for root in roots {
                let git = Repository::load_as(&root, repository::Reading::all());
                if let Some(error) = git.error {
                    return Err(error);
                }
                changed.extend(git.changes.into_iter().map(|change| change.path));
            }
            Ok(changed)
        });
        let changed = load.await.or_else(Stop::warn)?;
        self.app(|app, w, cx| {
            app.close_some(w, cx, |tab| {
                let is_text = matches!(tab, Tab::Doc(_) | Tab::Linked(_)) || tab.book().is_some();
                is_text && !tab.dirty() && tab.file().is_none_or(|path| !changed.contains(path))
            });
        })
    }
}

impl Workbench {
    pub(super) fn files_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(act) = parse(id) {
            if let Some((path, _)) = self.changed_file() {
                self.act_on_file(act, &path, w, cx);
            }
            return;
        }
        match id {
            "git.openAllChanges" => self.open_all_changes(w, cx),
            "git.closeAllDiffEditors" => self.close_some(
                w,
                cx,
                |tab| matches!(tab, Tab::Diff(editor, _) if editor.git.is_some()),
            ),
            "git.closeAllUnmodifiedEditors" => {
                self.git_flow(w, cx, async |flow| flow.close_unmodified().await)
            }
            "git.refresh" => self.look_again(cx),
            _ => self.choose_output(None, false, w, cx),
        }
    }

    /// The same for a file that an extension names.
    pub(super) fn file_named(
        &mut self,
        id: &str,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let act = parse(id);
        if let Some(act) = act {
            self.act_on_file(act, path, w, cx);
        }
        act.is_some()
    }

    /// The change of a file that is not staged comes first.
    fn change_of(&self, path: &Path) -> Option<&Change> {
        let known = self.repositories.holder(path);
        let known = known.filter(|_| self.changes.together.on);
        let git = known.map_or(&self.git, |known| self.state_of(known));
        let mut changes: Vec<_> = (git.changes.iter())
            .filter(|change| change.path == path)
            .collect();
        changes.sort_by_key(|change| change.staged);
        changes.first().copied()
    }

    /// Whether such a command can do something now.
    pub(super) fn file_command_fits(&self, id: &str) -> bool {
        let has_repository = !self.git.branch.is_empty();
        let file = || self.changed_file().map(|(path, _)| path);
        match parse(id) {
            Some(Act::Rename | Act::Delete) => {
                has_repository && file().is_some_and(|path| self.reaches(&path))
            }
            Some(_) => file().is_some_and(|path| self.change_of(&path).is_some()),
            None => has_repository || id == "git.showOutput",
        }
    }

    fn act_on_file(&mut self, act: Act, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        if !self.enter_around(path, w, cx) {
            return;
        }
        let path = path.to_owned();
        match act {
            Act::Rename => {
                return self.git_flow(w, cx, async move |flow| flow.rename(path).await);
            }
            Act::Delete => {
                return self.git_flow(w, cx, async move |flow| flow.delete_file(path).await);
            }
            _ => {}
        }
        let Some(change) = self.change_of(&path).cloned() else {
            return self.message("info", "This file has no changes.", cx);
        };
        match act {
            Act::OpenChange => self.compare_change(change, false, w, cx),
            Act::OpenFile => self.open_changed_file(&change, w, cx),
            Act::OpenHead => self.open_head(change, w, cx),
            _ => self.git_flow(w, cx, async move |flow| flow.ignore(path).await),
        }
    }

    /// From a comparison, the file opens where that one was.
    fn open_changed_file(&mut self, change: &Change, w: &mut Window, cx: &mut Context<Self>) {
        if change.is_submodule() {
            return self.show_submodule(change, w, cx);
        }
        let line = match self.front_tab() {
            Some(Tab::Diff(editor, _)) if !change.staged => {
                let seen = editor.viewport();
                seen.and_then(|seen| editor.modified_range(seen))
                    .map(|range| range.start)
            }
            _ => None,
        };
        match change.open_path() {
            Ok(path) => {
                self.open_file(path, line, w, cx);
            }
            Err(error) => self.message("error", format!("{error:#}"), cx),
        }
    }

    /// A submodule is no file that an editor could open, so Explorer shows
    /// its folder.
    pub(super) fn show_submodule(
        &mut self,
        change: &Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if change.status == "D" {
            let text = format!(
                "The submodule \"{}\" is not there any more.",
                name(&change.path)
            );
            return self.message("info", text, cx);
        }
        self.file_command(file_commands::SHOW, Some(change.path.clone()), w, cx);
    }

    pub(super) fn open_head(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        let encoding = self.comparison_encoding(&change.path);
        let path = change.path.clone();
        let load = cx.background_spawn(async move { change.head_text(encoding) });
        cx.spawn_in(w, async move |this, cx| {
            let text = load.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let title = name(&path);
                let uri = crate::address::with("code-gpui-head:", &path);
                let (Ok(Some(text)), Some(uri)) = (text, uri) else {
                    let text = format!("HEAD version of \"{title}\" is not available.");
                    return app.message("warn", text, cx);
                };
                app.show_version(&path, uri, format!("{title} (HEAD)"), text, None, w, cx);
            });
        })
        .detach();
    }

    /// Show a text that only Git has.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn show_version(
        &mut self,
        path: &Path,
        uri: String,
        title: String,
        text: String,
        at: Option<Pos>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An open one may be from before the last commit.
        let known = self.tabs.iter().find_map(|tab| match tab {
            Tab::Virtual(doc) if doc.uri == uri => Some(doc.version + 1),
            _ => None,
        });
        let document = host::VirtualDocument {
            draft: None,
            draft_history: None,
            crlf: None,
            debug_session: None,
            debug_context: None,
            writable: false,
            request_id: None,
            label: host::VirtualLabel {
                model: 0,
                uri,
                title,
                resource_label: Some(workspace::full_label(path)),
                description: None,
            },
            language_id: document::language(path).to_owned(),
            text,
            version: known.unwrap_or_default(),
            anchor: at,
            active_position: at,
            placement: host::Placement::default(),
        };
        self.virtual_document(document, w, cx);
    }

    fn open_all_changes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let fits = |change: &&Change| !change.staged && !change.status.contains('D');
        let changes = self.git.changes.iter().filter(fits);
        let paths: Vec<_> = changes.map(|change| change.path.clone()).collect();
        for path in paths {
            let placement = host::Placement {
                background: true,
                preview: Some(false),
                preserve_focus: true,
                ..Default::default()
            };
            self.open_file_as(&path, None, true, placement, w, cx);
        }
    }

    fn close_some(&mut self, w: &mut Window, cx: &mut Context<Self>, fits: impl Fn(&Tab) -> bool) {
        let tabs = self.tabs.iter().filter(|tab| fits(tab));
        let ids: Vec<_> = tabs.map(Tab::tab_id).collect();
        if !ids.is_empty() {
            self.close_tabs(&ids, true, w, cx);
        }
    }

    /// Show a list of files with one more line, and save it.
    fn add_line(
        &mut self,
        list: &Path,
        line: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Step {
        let failed = |error: anyhow::Error| {
            Stop::Say("error", format!("Could not change .gitignore. {error:#}"))
        };
        self.open_file(list, None, w, cx);
        let ix = self.index(list).and_then(|ix| self.model_index(ix));
        let doc = ix.and_then(|ix| self.tabs[ix].doc());
        let (Some(ix), Some(doc)) = (ix, doc) else {
            return Err(Stop::Quiet);
        };
        let text = with_line(&doc.text, line);
        self.write_text(ix, &text, w, cx).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_signs_are_no_patterns() {
        assert_eq!(pattern(Path::new("a b/c.txt")), "a b/c.txt");
        assert_eq!(pattern(Path::new("a/[id].ts")), "a/\\[id].ts");
        assert_eq!(pattern(Path::new("#one#")), "\\#one#");
        assert_eq!(pattern(Path::new("!two")), "\\!two");
        #[cfg(windows)]
        assert_eq!(pattern(Path::new("a\\b")), "a/b");
        #[cfg(unix)]
        assert_eq!(pattern(Path::new("a*\\b")), "a\\*\\\\b");
    }

    #[test]
    fn a_new_line_comes_after_the_last_one() {
        assert_eq!(with_line("", "x"), "x\n");
        assert_eq!(with_line("a\n", "x"), "a\nx\n");
        assert_eq!(with_line("a", "x"), "a\nx\n");
        assert_eq!(with_line("a\n  ", "x"), "a\nx\n");
        assert_eq!(with_line("a\n\n", "x"), "a\n\nx\n");
    }
}
