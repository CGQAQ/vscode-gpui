//! What is not saved in a notebook survives a restart, a crash and another
//! extension host. The host writes it into a file beside the session a moment
//! after each change.
use super::*;
use crate::workbench::session::KeptNotebook;
use crate::workbench::windows::Next;
use std::time::Instant;
use unopened::Why;

/// Some kernels print all the time, so this many looks are the most to wait.
const PATIENCE: u32 = 8;
/// The host is busy with something else after this long.
const LATE: Duration = Duration::from_secs(30);
/// How long a window waits for the last changes when it closes.
const LAST: Duration = Duration::from_secs(10);

const NOT_KEPT: &str =
    "The following editors with unsaved changes could not be saved to the backup location.";
const ADVICE: &str =
    "Try saving or reverting the editors with unsaved changes first and then try again.";

/// The changes of one notebook and the file that has them.
#[derive(Default)]
pub(super) struct Draft {
    file: Option<PathBuf>,
    changes: u64,
    /// How many of them are in the file.
    held: u64,
    asked: Option<(u64, Instant)>,
    /// The changes that the host could not write.
    failed: Option<u64>,
    /// How many there were at the last look, and for how many looks they grow.
    seen: u64,
    grew: u32,
}

impl Draft {
    /// A notebook that opened, with the file that it comes from.
    pub fn new(file: Option<PathBuf>, dirty: bool) -> Self {
        let held = u64::from(file.is_some());
        Self {
            file,
            changes: u64::from(dirty),
            held: held.min(u64::from(dirty)),
            ..Default::default()
        }
    }

    pub fn changed(&mut self) {
        self.changes += 1;
    }

    fn is_current(&self) -> bool {
        self.file.is_some() && self.held == self.changes
    }

    fn has_failed(&self) -> bool {
        self.failed == Some(self.changes)
    }

    /// Whether the host has to write them now. Asked once in a moment.
    fn is_due(&mut self) -> bool {
        if self.is_current() || self.has_failed() {
            return false;
        }
        let quiet = self.seen == self.changes;
        self.seen = self.changes;
        self.grew += 1;
        let waits = |(_, at): (u64, Instant)| at.elapsed() < LATE;
        (quiet || self.grew > PATIENCE) && !self.asked.is_some_and(waits)
    }
}

impl Notebook {
    /// Counts what is not saved yet, if its file can get that.
    pub(in crate::workbench) fn changes(&self) -> Option<u64> {
        let can = self.dirty && !self.is_draft() && !self.disconnected;
        can.then_some(self.draft.changes)
    }

    /// Whether a save has to wait for another one or for an input method.
    pub(in crate::workbench) fn is_busy(&self, cx: &App) -> bool {
        let mut cells = self.cells.iter();
        self.saving() || cells.any(|cell| cell.editor.read(cx).is_composing())
    }

    /// Whether its changes go into a file beside the session. The host has its
    /// own files about interactive windows and REPLs without a file.
    fn has_draft(&self) -> bool {
        self.dirty && self.backup().is_none() && !self.is_scratch()
    }

    pub(super) fn draft_file(&self) -> Option<&Path> {
        self.draft.file.as_deref()
    }

    /// A name for messages about its file. Editors have larger numbers.
    pub(in crate::workbench) fn number(&self) -> u64 {
        let start = self.id.get(..8).unwrap_or("");
        u64::from_str_radix(start, 16).unwrap_or(0)
    }

    /// The name of the page that waits for this notebook.
    pub(super) fn page(&self) -> Option<&Path> {
        let file = self.draft_file().filter(|_| self.dirty);
        (self.path.as_deref()).or(self.backup()).or(file)
    }

    /// Whether another extension host can show all of it again.
    pub(super) fn can_come_back(&self) -> bool {
        if self.has_draft() {
            self.draft.is_current()
        } else {
            self.backup().is_some() || self.path.is_some()
        }
    }
}

impl Tab {
    /// Whether the next session has what is not saved in this notebook.
    pub(in crate::workbench) fn is_drafted(&self) -> bool {
        matches!(self, Self::Notebook(book) if book.has_draft() && book.draft.is_current())
    }
}

/// How a window deals with the drafts of its notebooks.
#[derive(Default)]
pub(in crate::workbench) struct Drafts {
    /// Those of the last session that did not come back yet.
    waiting: Vec<KeptNotebook>,
    /// The window closes as soon as the host has written the last changes.
    leaving: bool,
    /// It has waited long enough.
    settled: bool,
    /// The user knows that something gets lost.
    anyway: bool,
}

fn forget(file: &Path) {
    if let Err(error) = std::fs::remove_file(file)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("Could not remove {}. {error}", file.display());
    }
}

impl Workbench {
    /// Look after the files of all notebooks. This runs every moment.
    pub(in crate::workbench) fn check_drafts(&mut self) {
        let mut due = vec![];
        for (ix, tab) in self.tabs.iter_mut().enumerate() {
            let Tab::Notebook(book) = tab else { continue };
            if !book.has_draft() {
                if let Some(file) = book.draft.file.take() {
                    forget(&file);
                }
            } else if !book.disconnected && book.draft.is_due() {
                due.push(ix);
            }
        }
        for ix in due {
            self.ask_for_draft(ix);
        }
    }

    fn ask_for_draft(&mut self, ix: usize) {
        let (Some(store), true) = (&self.session, self.host.is_some()) else {
            return;
        };
        let Tab::Notebook(book) = &mut self.tabs[ix] else {
            return;
        };
        let count = book.draft.changes;
        book.draft.asked = Some((count, Instant::now()));
        book.draft.grew = 0;
        let part = store.notebooks().join(format!("{}-{count}.part", book.id));
        let event =
            json!({"type":"notebook", "op":"draft", "id":book.id, "file":part, "count":count});
        self.send(event);
    }

    /// The host has written the changes of a notebook, or tells why not.
    pub(super) fn drafted(&mut self, ix: usize, part: &Path, count: u64, error: Option<String>) {
        let Some(store) = self.session.clone() else {
            return forget(part);
        };
        let Tab::Notebook(book) = &mut self.tabs[ix] else {
            return;
        };
        book.draft.asked = None;
        if !book.has_draft() {
            return forget(part);
        }
        let file = (book.draft.file.clone()).unwrap_or_else(|| store.notebook_file(&book.id));
        let result = match error {
            Some(error) => Err(anyhow::anyhow!(error)),
            None => store.keep_notebook(part, &file),
        };
        match result {
            Ok(()) => {
                book.draft.file = Some(file);
                book.draft.held = count;
                book.draft.failed = None;
            }
            Err(error) => {
                book.draft.failed = Some(count);
                let text = format!("Could not back up {}. {error:#}", book.title);
                forget(part);
                self.log(text);
            }
        }
    }

    /// A notebook closes, and nobody wants its changes.
    pub(in crate::workbench) fn drop_draft(&self, ix: usize) {
        if let Tab::Notebook(book) = &self.tabs[ix]
            && let Some(file) = &book.draft.file
        {
            forget(file);
        }
    }

    /// The same when the window closes, for all notebooks or for those that
    /// were saved a moment ago.
    pub(in crate::workbench) fn drop_drafts(&self, all: bool) {
        for (ix, tab) in self.tabs.iter().enumerate() {
            if all || matches!(tab, Tab::Notebook(book) if !book.has_draft()) {
                self.drop_draft(ix);
            }
        }
    }

    /// Whether the host still has to write some of the first `count` changes.
    fn is_late(&self, id: &str, count: u64) -> bool {
        self.notebook_by_id(id)
            .is_some_and(|ix| match &self.tabs[ix] {
                Tab::Notebook(book) => {
                    let draft = &book.draft;
                    let failed = draft.failed.is_some_and(|failed| failed >= count);
                    !book.disconnected && book.has_draft() && draft.held < count && !failed
                }
                _ => false,
            })
    }

    /// Wait for what the host has to write. Answers whether the window waits.
    /// `silent` is whether it closes without a question about the changes.
    pub(in crate::workbench) fn waits_for_drafts(
        &mut self,
        next: &Next,
        silent: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.drafts.leaving {
            return true;
        }
        if self.drafts.settled || self.session.is_none() {
            return false;
        }
        let mut wanted = vec![];
        for (ix, tab) in self.tabs.iter().enumerate() {
            if let Tab::Notebook(book) = tab
                && book.has_draft()
                && !book.draft.is_current()
            {
                wanted.push((ix, book.id.clone(), book.draft.changes));
            }
        }
        if wanted.is_empty() {
            return false;
        }
        for (ix, id, count) in &wanted {
            if self.is_late(id, *count) {
                self.ask_for_draft(*ix);
            }
        }
        self.drafts.leaving = true;
        let next = next.clone();
        let start = Instant::now();
        cx.spawn_in(w, async move |this, cx| {
            loop {
                let late = |app: &Self| wanted.iter().any(|(_, id, count)| app.is_late(id, *count));
                let late = this.read_with(cx, |app, _| late(app)).unwrap_or(false);
                if !late || start.elapsed() > LAST {
                    break;
                }
                let pause = Duration::from_millis(20);
                cx.background_executor().timer(pause).await;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                app.drafts.leaving = false;
                let lost = wanted.iter().filter_map(|(_, id, count)| {
                    let Tab::Notebook(book) = &app.tabs[app.notebook_by_id(id)?] else {
                        return None;
                    };
                    (book.has_draft() && book.draft.held < *count).then(|| book.title.clone())
                });
                let lost: Vec<_> = lost.collect();
                if silent && !lost.is_empty() {
                    app.ask_about_lost(&lost, next, w, cx);
                } else {
                    app.leave_settled(next, false, w, cx);
                }
            });
        })
        .detach();
        true
    }

    fn ask_about_lost(
        &mut self,
        names: &[String],
        next: Next,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anyway = match next {
            Next::Reload { .. } => "Reload Anyway",
            Next::Close if windows::ends(w, cx) => "Quit Anyway",
            _ => "Close Anyway",
        };
        crate::workbench::front::bring(w, cx);
        let detail = format!("{}\n{ADVICE}", names.join("\n"));
        let answer = w.ask(
            PromptLevel::Critical,
            NOT_KEPT,
            Some(&detail),
            &["OK", anyway],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let anyway = answer.await == Ok(1);
            let _ = this.update_here(cx, |app, w, cx| match anyway {
                true => app.leave_settled(next, true, w, cx),
                false => windows::stay(cx),
            });
        })
        .detach();
    }

    fn leave_settled(&mut self, next: Next, anyway: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.drafts.settled = true;
        self.drafts.anyway = anyway;
        // The user has answered this before the window began to wait.
        self.terminals.may_end = true;
        self.leave_now(next, w, cx);
        self.terminals.may_end = false;
        self.drafts.settled = false;
        self.drafts.anyway = false;
    }

    /// Whether the next session gets this notebook. The last output may be
    /// missing, as kernels go on while the user answers a question.
    pub(in crate::workbench) fn takes_draft(&self, tab: &Tab) -> bool {
        let Tab::Notebook(book) = tab else {
            return false;
        };
        let is_there = book.draft.file.is_some() && !book.draft.has_failed();
        book.has_draft() && (is_there || self.drafts.anyway)
    }

    /// The last session had these.
    pub(in crate::workbench) fn find_drafts(&mut self, store: &session::Store) {
        self.drafts.waiting = store.kept_notebooks();
    }

    /// Extensions read notebooks, so there is nothing to show without them.
    pub(in crate::workbench) fn reads_notebooks(&self) -> bool {
        self.is_trusted() && !self.disable_extensions
    }

    /// The page for a notebook of the last session. Files that only exist for
    /// a session have another name in the next one.
    pub(in crate::workbench) fn page_of_draft(&self, path: &Path) -> Option<PathBuf> {
        let is_one = |kept: &&KeptNotebook| {
            kept.page() == path
                || (kept.path.is_none() && kept.file.file_name() == path.file_name())
        };
        let kept = self.drafts.waiting.iter().find(is_one);
        let page = kept.filter(|_| self.reads_notebooks())?.page();
        self.unopened_index(page).is_none().then(|| page.to_owned())
    }

    pub(in crate::workbench) fn title_of_draft(&self, page: &Path) -> Option<String> {
        let kept = self.drafts.waiting.iter().find(|kept| kept.page() == page);
        kept.map(KeptNotebook::title)
    }

    /// Open a tab for each draft that no tab of the session was about.
    pub(in crate::workbench) fn recall_drafts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let titles = self.drafts.waiting.iter().map(KeptNotebook::title);
        let titles: Vec<_> = titles.collect();
        // The editors of the last session come first, and know their places.
        if titles.is_empty() || self.distant.earlier.is_some() {
            return;
        }
        if !self.reads_notebooks() {
            let text = format!(
                "Unsaved changes in {} come back when extensions run in this window.",
                titles.join(", ")
            );
            return self.message("info", text, cx);
        }
        for kept in self.drafts.waiting.clone() {
            let page = kept.page();
            if self.unopened_index(page).is_none() {
                let placement = host::Placement {
                    background: !self.tabs.is_empty(),
                    preview: Some(false),
                    ..Default::default()
                };
                self.show_unopened(page.to_owned(), Why::Notebook(None), placement, w, cx);
            }
        }
    }

    /// The host has to know all drafts before anyone opens a notebook.
    pub(in crate::workbench) fn tell_drafts(&self) {
        let files = self.drafts.waiting.iter();
        let files: Vec<_> = files
            .map(|kept| json!({"uri":kept.uri, "file":kept.file}))
            .collect();
        if !files.is_empty() && self.reads_notebooks() {
            self.send(json!({"type":"notebook", "op":"drafts", "files":files}));
        }
    }

    /// A notebook has its changes again.
    pub(super) fn draft_opened(&mut self, file: &Path) {
        self.drafts.waiting.retain(|kept| kept.file != file);
    }

    /// No extension could show the notebook, and it would come back forever.
    pub(in crate::workbench) fn ask_to_discard_draft(
        &mut self,
        page: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(title) = self.title_of_draft(&page) else {
            return;
        };
        let question = format!("Discard the unsaved changes in {title}?");
        let answer = w.ask(
            PromptLevel::Warning,
            &question,
            Some("Nothing brings them back."),
            &["Discard Changes", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_here(cx, |app, w, cx| app.discard_draft(&page, w, cx));
            }
        })
        .detach();
    }

    fn discard_draft(&mut self, page: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let waiting = &mut self.drafts.waiting;
        let Some(at) = waiting.iter().position(|kept| kept.page() == page) else {
            return;
        };
        let kept = waiting.remove(at);
        forget(&kept.file);
        self.send(json!({"type":"notebook", "op":"forgetDraft", "uri":kept.uri}));
        match kept.path {
            Some(path) if crate::remote::is(&path) || path.is_file() => {
                self.open_as_notebook(path, None, Default::default(), w, cx);
            }
            _ => {
                if let Some(ix) = self.unopened_index(page) {
                    self.close(ix, w, cx);
                }
            }
        }
    }

    /// Why the extension host can't start again because of a notebook.
    pub(in crate::workbench) fn notebooks_hold_host(&self) -> Option<&'static str> {
        let mut why = None;
        for tab in &self.tabs {
            let Tab::Notebook(book) = tab else { continue };
            if book.disconnected || book.is_interactive() && book.can_come_back() {
                continue;
            }
            if !book.can_come_back() || book.saving() {
                return Some(
                    "Save or close the open notebooks before restarting the extension host.",
                );
            }
            if book.cells.iter().any(|cell| cell.running) {
                why = Some(
                    "Wait until the cells of the open notebooks have run before restarting the extension host.",
                );
            }
        }
        why
    }

    /// The notebooks among these tabs that are saved somewhere, and the names
    /// of those with changes.
    pub(in crate::workbench) fn reverted_notebooks(
        &self,
        tabs: &[usize],
    ) -> (Vec<String>, Vec<String>) {
        let (mut books, mut dirty) = (vec![], vec![]);
        for &ix in tabs {
            if let Tab::Notebook(book) = &self.tabs[self.groups.text_tab(ix)]
                && (book.path.is_some() || book.provided)
                && !book.is_interactive()
                && !books.contains(&book.id)
            {
                books.push(book.id.clone());
                dirty.extend(book.dirty.then(|| book.title.clone()));
            }
        }
        (books, dirty)
    }

    /// Bring notebooks back to what is in their files.
    pub(in crate::workbench) fn revert_notebooks(&self, books: Vec<String>) {
        for id in books {
            self.send(json!({"type":"notebook", "op":"reload", "id":id}));
        }
    }

    /// The host that comes next reads this notebook again.
    pub(super) fn wait_for_host(&mut self, ix: usize) {
        let Tab::Notebook(book) = &mut self.tabs[ix] else {
            return;
        };
        if let Some(file) = book.draft.file.take().filter(|_| book.dirty) {
            match KeptNotebook::read(&file) {
                Ok(kept) => self.drafts.waiting.push(kept),
                Err(error) => self.log(format!("Could not read {}. {error:#}", file.display())),
            }
        }
    }

    /// The files of the session are in another folder now.
    pub(in crate::workbench) fn follow_notebook_drafts(&mut self) {
        let Some(folder) = self.session.as_ref().map(|store| store.notebooks()) else {
            return;
        };
        let follow = |file: &mut PathBuf| {
            if let Some(name) = file.file_name().map(ToOwned::to_owned) {
                *file = folder.join(name);
            }
        };
        for tab in &mut self.tabs {
            match tab {
                Tab::Notebook(book) => book.draft.file.iter_mut().for_each(follow),
                Tab::Unopened(page) if session::is_kept_notebook(&page.path) => {
                    follow(&mut page.path);
                }
                _ => {}
            }
        }
        for kept in &mut self.drafts.waiting {
            follow(&mut kept.file);
        }
        self.tell_drafts();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_writes_once_the_user_stops() {
        let mut draft = Draft::new(None, false);
        assert!(!draft.is_current());
        draft.changed();
        assert!(!draft.is_due());
        draft.changed();
        assert!(!draft.is_due());
        assert!(draft.is_due());
        draft.asked = Some((draft.changes, Instant::now()));
        assert!(!draft.is_due());
        // More changes came while the host was writing.
        draft.changed();
        (draft.file, draft.held, draft.asked) = (Some("a".into()), 2, None);
        assert!(!draft.is_current());
        assert!(!draft.is_due() && draft.is_due());
        draft.held = 3;
        assert!(draft.is_current() && !draft.is_due());
    }

    #[test]
    fn a_kernel_that_never_stops_does_not_keep_the_file_old() {
        let mut draft = Draft::new(None, false);
        let looks = (0..20).position(|_| {
            draft.changed();
            draft.is_due()
        });
        assert_eq!(looks, Some(PATIENCE as usize));
    }

    #[test]
    fn changes_that_failed_are_not_tried_again() {
        let mut draft = Draft::new(None, true);
        draft.failed = Some(1);
        assert!(!draft.is_due() && !draft.is_due());
        draft.changed();
        assert!(!draft.is_due() && draft.is_due());
    }

    #[test]
    fn a_notebook_from_a_file_has_its_changes_there() {
        assert!(Draft::new(Some("a".into()), true).is_current());
        let same = Draft::new(Some("a".into()), false);
        assert_eq!((same.changes, same.held), (0, 0));
    }
}
