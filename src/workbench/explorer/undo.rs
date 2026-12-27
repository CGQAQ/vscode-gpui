//! Undo and redo for what Explorer did to files. Each step back is an ordinary
//! operation, so extensions hear of it, open editors follow and the same
//! checks apply.
use super::*;
use std::sync::Arc;
use workspace::kept::Kept;

/// What takes the last operation back.
#[derive(Clone)]
pub(super) enum Change {
    Restore(Arc<Vec<Kept>>),
    Remove(Vec<PathBuf>),
    Move(Vec<(PathBuf, PathBuf)>),
    /// Only the linked texts change.
    Texts,
    /// Says why there is no way back.
    Lost(String),
}

/// When `explorer.confirmUndo` asks before an undo.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Care {
    Verbose,
    Usual,
    /// A new file may have been filled since.
    Always,
}

impl Care {
    fn asks(self, level: &str) -> bool {
        match self {
            Self::Always => true,
            Self::Usual => level != "light",
            Self::Verbose => level == "verbose",
        }
    }
}

#[derive(Clone)]
pub(super) struct Entry {
    title: String,
    care: Care,
    change: Change,
    /// The edits of extensions that went with it, or 0.
    link: u64,
    /// The edit of an extension that did it and more, or 0.
    group: u64,
}

/// Who asked for an operation.
#[derive(Clone, Default)]
pub(super) enum Origin {
    #[default]
    User,
    Undo(Entry),
    Redo(Entry),
}

impl Origin {
    fn new(entry: Entry, redo: bool) -> Self {
        if redo {
            Self::Redo(entry)
        } else {
            Self::Undo(entry)
        }
    }

    /// The edits that go back with it, or forth. Extensions make no new ones.
    pub fn link(&self) -> Option<(u64, bool)> {
        let (entry, undo) = match self {
            Self::User => return None,
            Self::Undo(entry) => (entry, true),
            Self::Redo(entry) => (entry, false),
        };
        (entry.link != 0).then_some((entry.link, undo))
    }

    /// Extensions don't hear in advance of what takes back or repeats their
    /// own edits.
    pub fn is_quiet(&self) -> bool {
        self.link().is_some() || self.group().is_some()
    }

    /// The group to go on with, and whether it is Redo.
    fn group(&self) -> Option<(u64, bool)> {
        let (entry, redo) = match self {
            Self::User => return None,
            Self::Undo(entry) => (entry, false),
            Self::Redo(entry) => (entry, true),
        };
        (entry.group != 0).then_some((entry.group, redo))
    }

    /// A failure must not lose contents that exist nowhere else.
    pub fn retry(&self) -> Self {
        let restores = |entry: &Entry| matches!(entry.change, Change::Restore(_));
        match self {
            Self::Undo(entry) if restores(entry) => Self::Undo(entry.clone()),
            Self::Redo(entry) if restores(entry) => Self::Redo(entry.clone()),
            _ => Self::User,
        }
    }

    /// Goes in front of an error.
    pub fn failure(&self) -> Option<String> {
        match self {
            Self::User => None,
            Self::Undo(entry) => Some(format!("Could not undo “{}”", entry.title)),
            Self::Redo(entry) => Some(format!("Could not redo “{}”", entry.title)),
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

const EDIT: &str = "Workspace Edit";
const STEPS: usize = 100;
/// Contents of deleted files stay in memory.
const BYTES: u64 = 2 * workspace::kept::TOTAL;

impl History {
    fn list(&mut self, redo: bool) -> &mut Vec<Entry> {
        if redo { &mut self.redo } else { &mut self.undo }
    }

    /// The operation did not happen after all.
    pub fn put_back(&mut self, origin: Origin) {
        match origin {
            Origin::User => {}
            Origin::Undo(entry) => self.undo.push(entry),
            Origin::Redo(entry) => self.redo.push(entry),
        }
    }

    fn done(&mut self, origin: Origin, title: String, care: Care, change: Change) {
        match origin {
            Origin::User => self.add(Entry {
                title,
                care,
                change,
                link: 0,
                group: 0,
            }),
            Origin::Undo(entry) => self.redo.push(Entry { change, ..entry }),
            Origin::Redo(entry) => self.undo.push(Entry { change, ..entry }),
        }
        let excess = self.undo.len().saturating_sub(STEPS);
        self.undo.drain(..excess);
        let mut bytes = 0;
        for entry in self.redo.iter_mut().chain(self.undo.iter_mut().rev()) {
            if let Change::Restore(kept) = &entry.change {
                bytes += kept.iter().map(Kept::bytes).sum::<u64>();
                if bytes > BYTES {
                    entry.change = Change::Lost("Later deletions took its place.".into());
                }
            }
        }
    }

    fn add_texts(&mut self, title: String, link: u64, group: u64) {
        self.add(Entry {
            title,
            care: Care::Verbose,
            change: Change::Texts,
            link,
            group,
        });
    }

    fn has(&self, group: u64) -> bool {
        self.undo.iter().any(|entry| entry.group == group)
    }

    fn add(&mut self, entry: Entry) {
        self.redo.clear();
        self.undo.push(entry);
    }

    /// The last operation is a part of this edit.
    pub fn join(&mut self, group: u64) {
        if let Some(entry) = self.undo.last_mut() {
            entry.group = group;
        }
    }

    /// The next step of the group.
    fn next_of(&mut self, group: u64, redo: bool) -> Option<Entry> {
        let list = self.list(redo);
        let at = list.iter().rposition(|entry| entry.group == group)?;
        Some(list.remove(at))
    }

    /// The step to start with, so that these texts go back or forth. Undo can
    /// start in a text, and a group goes back in order.
    fn start_of(&mut self, link: u64, redo: bool) -> Option<usize> {
        let list = self.list(redo);
        let at = list.iter().position(|entry| entry.link == link)?;
        match list[at].group {
            0 => Some(at),
            group => list.iter().rposition(|entry| entry.group == group),
        }
    }

    fn title(&self, at: usize) -> &str {
        let entry = &self.undo[at];
        let parts = self.undo.iter().filter(|one| one.group == entry.group);
        match entry.group != 0 && parts.count() > 1 {
            true => EDIT,
            false => &entry.title,
        }
    }

    /// What a question calls the last step, and how much it needs one.
    fn summary(&self) -> Option<(&str, Care)> {
        let last = self.undo.last()?;
        let parts = self.undo.iter().rev();
        let parts = parts.take_while(|entry| last.group != 0 && entry.group == last.group);
        let (count, care) = parts.fold((0, last.care), |(count, care), entry| {
            (count + 1, care.max(entry.care))
        });
        let title = if count > 1 { EDIT } else { &last.title };
        Some((title, care))
    }

    #[cfg(feature = "smoke")]
    pub fn titles(&self) -> [Vec<&str>; 2] {
        [&self.undo, &self.redo].map(|list| list.iter().map(|entry| entry.title.as_str()).collect())
    }
}

/// “a.txt” or “3 files”.
fn what<'a>(mut paths: impl ExactSizeIterator<Item = &'a Path>) -> String {
    match paths.len() {
        1 => name(paths.next().unwrap()),
        count => format!("{count} files"),
    }
}

pub(super) fn created(path: &Path) -> (String, Care, Change) {
    let title = format!("Create {}", name(path));
    (title, Care::Always, Change::Remove(vec![path.to_owned()]))
}

pub(super) fn copied(paths: Vec<PathBuf>) -> (String, Care, Change) {
    let title = format!("Copy {}", what(paths.iter().map(PathBuf::as_path)));
    (title, Care::Usual, Change::Remove(paths))
}

/// Takes the old and the new path of each item.
pub(super) fn moved(pairs: &[(&Path, &Path)]) -> (String, Care, Change) {
    let title = match pairs {
        [(from, to)] if from.parent() == to.parent() => {
            format!("Rename {} to {}", name(from), name(to))
        }
        _ => format!("Move {}", what(pairs.iter().map(|(from, _)| *from))),
    };
    let back = |(from, to): &(&Path, &Path)| (to.to_path_buf(), from.to_path_buf());
    let change = Change::Move(pairs.iter().map(back).collect());
    (title, Care::Verbose, change)
}

/// Takes what could be kept of each item, in the same order.
pub(super) fn deleted(
    paths: &[&Path],
    kept: Vec<Result<Kept>>,
    trash: bool,
) -> (String, Care, Change) {
    let title = format!("Delete {}", what(paths.iter().copied()));
    let lost = |(path, kept): (&&Path, Result<Kept>)| {
        kept.map_err(|error| {
            let hint = if trash {
                format!(" Look for it in the {BIN}.")
            } else {
                String::new()
            };
            format!("“{}” was not kept. {error:#}{hint}", name(path))
        })
    };
    let kept = paths.iter().zip(kept).map(lost).collect::<Result<_, _>>();
    let change = match kept {
        Ok(kept) => Change::Restore(Arc::new(kept)),
        Err(why) => Change::Lost(why),
    };
    (title, Care::Verbose, change)
}

impl Explorer {
    /// Texts that an edit of an extension changed between its operations.
    pub(in crate::workbench) fn did_texts(&mut self, title: String, link: u64, group: u64) {
        self.history.add_texts(title, link, group);
    }

    pub(in crate::workbench) fn has_steps(&self, group: u64) -> bool {
        self.history.has(group)
    }
}

impl Workbench {
    pub(in crate::workbench) fn undoes_files(&self) -> bool {
        self.settings.get("explorer.enableUndo", "") != false
    }

    /// An operation is complete.
    pub(super) fn did(
        &mut self,
        origin: Origin,
        (title, care, change): (String, Care, Change),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_names_again(cx);
        let link = origin.link();
        let group = origin.group();
        let is_new = matches!(origin, Origin::User);
        if self.undoes_files() {
            self.explorer.history.done(origin, title, care, change);
        } else {
            self.explorer.history = Default::default();
        }
        self.join_edits(is_new);
        if let Some((link, undo)) = link {
            self.replay_operation(link, undo, w, cx);
        }
        // The rest of an edit follows as soon as this step is complete.
        if let Some((group, redo)) = group
            && !self.after_texts(group, redo)
        {
            self.go_on_in_explorer(group, redo, w, cx);
        }
    }

    pub(in crate::workbench) fn go_on_in_explorer(
        &mut self,
        group: u64,
        redo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.defer_here(w, move |app, w, cx| {
            if !app.explorer.busy()
                && let Some(entry) = app.explorer.history.next_of(group, redo)
            {
                app.go_back(Origin::new(entry, redo), w, cx);
            }
        });
    }

    /// Edits of extensions belong to the last operation.
    pub(super) fn join_edits(&mut self, is_new: bool) {
        let last = self.explorer.history.undo.last().filter(|_| is_new);
        let title = last.map(|entry| entry.title.clone());
        let link = self.take_operation(title.as_deref());
        if let Some(entry) = self.explorer.history.undo.last_mut().filter(|_| link != 0) {
            entry.link = link;
        }
    }

    /// Undo in a text that an extension changed along with an operation takes
    /// back both. `false` means that the operation can't go back any more.
    pub(in crate::workbench) fn undoes_operation(
        &mut self,
        link: u64,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let place = move |app: &mut Self| app.explorer.history.start_of(link, !undo);
        let Some(at) = place(self).filter(|_| self.undoes_files()) else {
            return false;
        };
        if self.explorer.busy() {
            self.message("info", "Finish the pending file operation first.", cx);
            return true;
        }
        if !undo {
            let entry = self.explorer.history.list(true).remove(at);
            self.go_back(Origin::Redo(entry), w, cx);
            return true;
        }
        let question = question(self.explorer.history.title(at));
        let prompt = w.ask(PromptLevel::Info, &question, None, &["Yes", "No"], cx);
        cx.spawn_in(w, async move |this, cx| {
            let yes = matches!(prompt.await, Ok(0));
            let _ = this.update_here(cx, |app, w, cx| {
                if yes
                    && !app.explorer.busy()
                    && let Some(at) = place(app)
                {
                    let entry = app.explorer.history.undo.remove(at);
                    app.go_back(Origin::Undo(entry), w, cx);
                }
            });
        })
        .detach();
        true
    }

    /// Undo and redo belong to the files while Explorer has the keyboard.
    pub(in crate::workbench) fn undo_with_focus(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let files = matches!(id, "undo" | "redo") && self.explorer.focus.is_focused(w);
        if files {
            self.undo_files(id == "redo", w, cx);
        }
        files
    }

    pub(in crate::workbench) fn undo_files(
        &mut self,
        redo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.undoes_files() {
            return;
        }
        if self.explorer.busy() {
            return self.message("info", "Finish the pending file operation first.", cx);
        }
        let summary = self.explorer.history.summary();
        let summary = summary.map(|(title, care)| (question(title), care));
        let Some(entry) = self.explorer.history.list(redo).pop() else {
            return;
        };
        let level = self.settings.get("explorer.confirmUndo", "");
        let level = level.as_str().unwrap_or("default");
        let asks = summary.filter(|(_, care)| {
            !redo && !matches!(entry.change, Change::Lost(_)) && care.asks(level)
        });
        let Some((question, _)) = asks else {
            return self.go_back(Origin::new(entry, redo), w, cx);
        };
        let prompt = w.ask(PromptLevel::Info, &question, None, &["Yes", "No"], cx);
        cx.spawn_in(w, async move |this, cx| {
            let yes = matches!(prompt.await, Ok(0));
            let _ = this.update_here(cx, |app, w, cx| {
                let origin = Origin::Undo(entry);
                if yes {
                    app.go_back(origin, w, cx);
                } else {
                    app.explorer.history.put_back(origin);
                }
            });
        })
        .detach();
    }

    fn go_back(&mut self, mut origin: Origin, w: &mut Window, cx: &mut Context<Self>) {
        let ready = (origin.link()).is_none_or(|(link, undo)| self.operation_ready(link, undo, cx));
        let (Origin::Undo(entry) | Origin::Redo(entry)) = &mut origin else {
            return;
        };
        let change = entry.change.clone();
        // Extensions are asked again if their texts have changed since.
        let lost = if ready {
            0
        } else {
            std::mem::take(&mut entry.link)
        };
        let (failure, retry) = (origin.failure().unwrap(), origin.retry());
        if lost != 0 && matches!(change, Change::Texts) {
            // Says why, and the rest of the edit still goes back.
            self.replay_operation(lost, matches!(origin, Origin::Undo(_)), w, cx);
        }
        if let Err(error) = self.run_change(change, origin, w, cx) {
            self.explorer.history.put_back(retry);
            self.message("warn", format!("{failure}. {error:#}"), cx);
        }
    }

    fn run_change(
        &mut self,
        change: Change,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let operation = match change {
            Change::Lost(why) => anyhow::bail!("{why}"),
            Change::Texts => {
                self.did(origin, (String::new(), Care::Verbose, change), w, cx);
                return Ok(());
            }
            Change::Remove(paths) => {
                let there = paths.iter().any(|path| crate::remote::is(path));
                let trash = !there && self.settings.get("files.enableTrash", "") != false;
                let plan = self.plan_deletion(paths, trash, cx)?;
                return match self.loss_question(&plan) {
                    Some(question) => {
                        self.confirm_deletion(plan, question, origin, w, cx);
                        Ok(())
                    }
                    None => self.start_deletion(plan, origin, w, cx),
                };
            }
            Change::Restore(kept) if crate::remote::is(kept[0].path()) => {
                self.validate_restore(&kept)?;
                self.run_restore(kept, vec![], origin, w, cx);
                return Ok(());
            }
            Change::Restore(kept) => Operation {
                path: kept[0].path().to_owned(),
                folder: kept[0].folder(),
                kind: Kind::Restore(kept),
                origin,
            },
            Change::Move(pairs)
                if (pairs.iter().flat_map(|(from, to)| [from, to]))
                    .any(|path| crate::remote::is(path)) =>
            {
                return self.move_there(pairs, origin, w, cx);
            }
            Change::Move(pairs) => match &pairs[..] {
                [(from, to)] if from.parent() == to.parent() => {
                    let stamp = document::Stamp::read(from)
                        .with_context(|| format!("{} no longer exists", name(from)))?;
                    Operation {
                        path: from.clone(),
                        folder: from.is_dir(),
                        kind: Kind::Rename {
                            to: to.clone(),
                            stamp,
                        },
                        origin,
                    }
                }
                _ => {
                    let plan = transfer::Plan::moves(&self.workspace.project, &pairs)?;
                    Operation {
                        path: plan.folder().to_owned(),
                        folder: true,
                        kind: Kind::Transfer(Box::new(plan), false),
                        origin,
                    }
                }
            },
        };
        self.begin_file_operation(operation, w, cx)
    }

    pub(super) fn validate_restore(&self, kept: &[Kept]) -> Result<()> {
        for item in kept {
            let path = item.path();
            ensure!(
                self.workspace.project.folder(path).is_some()
                    && !self.workspace.project.is_root(path),
                "{} is outside the workspace",
                path.display()
            );
            // The other side refuses a name that is taken.
            ensure!(
                crate::remote::is(path)
                    || matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
                "“{}” already exists.",
                name(path)
            );
        }
        Ok(())
    }

    /// Writes off the UI thread. Text edits by extensions follow at the end.
    pub(super) fn run_restore(
        &mut self,
        kept: Arc<Vec<Kept>>,
        edits: Vec<host::Change>,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.explorer.trashing = Some(kept[0].path().to_owned());
        cx.spawn_in(w, async move |this, cx| {
            let (kept, done, error) = cx
                .background_spawn(async move {
                    for (done, item) in kept.iter().enumerate() {
                        if let Err(error) = item.restore() {
                            return (kept, done, Some(error));
                        }
                    }
                    let done = kept.len();
                    (kept, done, None)
                })
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.explorer.trashing = None;
                let failure = origin.failure();
                let mut retry = origin.retry();
                app.restored(&kept[..done], edits, origin, w, cx);
                if let (Some(error), Some(failure)) = (error, failure) {
                    if let Origin::Undo(entry) | Origin::Redo(entry) = &mut retry {
                        entry.change = Change::Restore(Arc::new(kept[done..].to_vec()));
                    }
                    app.explorer.history.put_back(retry);
                    app.message("warn", format!("{failure}. {error:#}"), cx);
                }
            });
        })
        .detach();
    }

    fn restored(
        &mut self,
        kept: &[Kept],
        edits: Vec<host::Change>,
        origin: Origin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace.refresh();
        self.refresh_git(cx);
        if kept.is_empty() {
            return cx.notify();
        }
        let paths: Vec<_> = kept.iter().map(|item| item.path().to_owned()).collect();
        self.send(restored_event(kept));
        if self.is_trusted() && !self.along(|app| app.workspace_edit(edits, w, cx)) {
            self.message(
                "warn",
                "Files changed in the meantime. Additional edits were skipped.",
                cx,
            );
        }
        self.expanded = true;
        for path in &paths {
            self.workspace.reveal(path);
        }
        self.explorer.selection.these(&paths);
        if let Some(ix) = self.workspace.position(&paths[0]) {
            self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        self.did(
            origin,
            (String::new(), Care::Verbose, Change::Remove(paths)),
            w,
            cx,
        );
        self.quick_files = Default::default();
        self.refresh_timeline(false, cx);
        cx.notify();
    }
}

fn question(title: &str) -> String {
    format!("Would you like to undo “{title}”?")
}

pub(super) fn restored_event(kept: &[Kept]) -> Value {
    let operations: Vec<_> = kept
        .iter()
        .map(|item| json!({"operation":"create","path":item.path(),"folder":item.folder()}))
        .collect();
    json!({"type":"fileOperation","operations":operations})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(history: &History) -> [Vec<String>; 2] {
        [&history.undo, &history.redo]
            .map(|list| list.iter().map(|entry| entry.title.clone()).collect())
    }

    fn remove(path: &str) -> Change {
        Change::Remove(vec![path.into()])
    }

    #[test]
    fn steps_go_back_and_forth_until_something_new_happens() {
        let mut history = History::default();
        for name in ["one", "two"] {
            let (title, care, change) = created(Path::new(name));
            history.done(Origin::User, title, care, change);
        }
        let last = history.undo.pop().unwrap();
        history.done(Origin::Undo(last), String::new(), Care::Usual, remove("x"));
        assert_eq!(titles(&history), [["Create one"], ["Create two"]]);
        // The question for a step stays the same in both directions.
        assert_eq!(history.redo[0].care, Care::Always);
        let last = history.redo.pop().unwrap();
        history.put_back(Origin::Redo(last));
        let last = history.redo.pop().unwrap();
        history.done(Origin::Redo(last), String::new(), Care::Usual, remove("x"));
        assert_eq!(titles(&history)[0], ["Create one", "Create two"]);
        let last = history.undo.pop().unwrap();
        history.done(Origin::Undo(last), String::new(), Care::Usual, remove("x"));
        let (title, care, change) = copied(vec!["a".into(), "b".into()]);
        history.done(Origin::User, title, care, change);
        assert_eq!(titles(&history)[0], ["Create one", "Copy 2 files"]);
        assert!(history.redo.is_empty());
        for _ in 0..STEPS {
            history.done(Origin::User, "more".into(), Care::Usual, remove("x"));
        }
        assert_eq!(history.undo.len(), STEPS);
    }

    #[test]
    fn an_edit_of_an_extension_is_one_step() {
        let mut history = History::default();
        let mut add = |step: (String, Care, Change), group| {
            history.done(Origin::User, step.0, step.1, step.2);
            history.join(group);
        };
        add(created(Path::new("own")), 0);
        add(created(Path::new("new")), 1);
        add(copied(vec!["copy".into()]), 1);
        assert_eq!(history.summary(), Some((EDIT, Care::Always)));
        for _ in 0..2 {
            let entry = history.next_of(1, false).unwrap();
            let origin = Origin::new(entry, false);
            assert_eq!(origin.group(), Some((1, false)));
            history.done(origin, String::new(), Care::Usual, remove("x"));
        }
        assert!(history.next_of(1, false).is_none());
        assert_eq!(history.summary(), Some(("Create own", Care::Always)));
        assert_eq!(titles(&history)[1], ["Copy copy", "Create new"]);
        let origin = Origin::new(history.next_of(1, true).unwrap(), true);
        assert_eq!(origin.group(), Some((1, true)));
        history.done(origin, String::new(), Care::Usual, remove("x"));
        // Only one step of the edit is left there.
        assert_eq!(history.summary(), Some(("Create new", Care::Always)));
    }

    #[test]
    fn undo_in_a_text_starts_with_the_end_of_the_edit() {
        let mut history = History::default();
        history.add_texts("Rename".into(), 5, 1);
        let (title, care, change) = created(Path::new("a"));
        history.done(Origin::User, title, care, change);
        history.join(1);
        history.add_texts("Rename".into(), 6, 1);
        let (title, care, change) = created(Path::new("b"));
        history.done(Origin::User, title, care, change);
        history.add_texts("Sort".into(), 7, 2);
        assert!(history.has(2) && !history.has(3));
        let starts = [5, 6, 7, 8].map(|link| history.start_of(link, false));
        assert_eq!(starts, [Some(2), Some(2), Some(4), None]);
        assert_eq!(
            [2, 3, 4].map(|at| history.title(at)),
            [EDIT, "Create b", "Sort"]
        );
        // The other steps stay.
        let links = [0; 3].map(|_| history.next_of(1, false).unwrap().link);
        assert_eq!(links, [6, 0, 5]);
        assert_eq!(titles(&history)[0], ["Create b", "Sort"]);
    }

    #[test]
    fn only_kept_contents_are_worth_another_try() {
        let entry = |change| Entry {
            title: "x".into(),
            care: Care::Usual,
            change,
            link: 0,
            group: 0,
        };
        let mut history = History::default();
        history.put_back(Origin::Undo(entry(remove("x"))).retry());
        assert_eq!(titles(&history), [[""; 0], [""; 0]]);
        let kept = Change::Restore(Arc::new(vec![]));
        history.put_back(Origin::Undo(entry(kept.clone())).retry());
        history.put_back(Origin::Redo(entry(kept)).retry());
        assert_eq!(titles(&history), [["x"], ["x"]]);
    }

    #[test]
    fn titles_say_what_happened() {
        let paths = ["a/one", "a/two", "b/one"].map(Path::new);
        let [one, two, other] = paths;
        assert_eq!(moved(&[(one, two)]).0, "Rename one to two");
        assert_eq!(moved(&[(one, other)]).0, "Move one");
        let (title, _, change) = moved(&[(one, other), (two, other)]);
        assert_eq!(title, "Move 2 files");
        assert!(matches!(change, Change::Move(pairs) if pairs[0] == (other.into(), one.into())));
        let (title, _, change) = deleted(&[one], vec![Err(anyhow!("It was too large."))], true);
        assert_eq!(title, "Delete one");
        let Change::Lost(why) = change else {
            panic!("Kept nothing")
        };
        assert!(why.starts_with("“one” was not kept. It was too large. Look for it"));
    }

    #[test]
    fn the_setting_decides_when_to_ask() {
        let asks = |care: Care| ["light", "default", "verbose"].map(|level| care.asks(level));
        assert_eq!(asks(Care::Always), [true, true, true]);
        assert_eq!(asks(Care::Usual), [false, true, true]);
        assert_eq!(asks(Care::Verbose), [false, false, true]);
    }

    #[test]
    fn old_contents_make_room_for_new_ones() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = workspace::canonicalize(dir.path())?;
        std::fs::create_dir(root.join("big"))?;
        for n in 0..10 {
            std::fs::File::create(root.join(format!("big/{n}")))?.set_len(5 << 20)?;
        }
        let mut history = History::default();
        for _ in 0..3 {
            let path = root.join("big");
            let kept = Kept::read(&root, &path, workspace::kept::TOTAL);
            let (title, care, change) = deleted(&[&path], vec![kept], false);
            history.done(Origin::User, title, care, change);
        }
        let lost = history
            .undo
            .iter()
            .map(|e| matches!(e.change, Change::Lost(_)));
        assert_eq!(lost.collect::<Vec<_>>(), [true, false, false]);
        Ok(())
    }
}
