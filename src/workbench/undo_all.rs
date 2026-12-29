//! A change in several files is one step. Undo in one of them asks whether to
//! take it back in all of them, and Redo does it again everywhere. Files that
//! it created, renamed or deleted belong to the step as well.
use super::*;
use gpui::{App, Div, div, px};
use gpui_kit::component::input::{Redo, Undo};
use std::collections::HashSet;

mod files;
mod group;
use files::{Obstacle, Steps};
use workspace::resource::{Backup, Operation};

/// How many of these changes can be taken back as one.
const MOST: usize = 100;
/// Contents of files that were created or deleted stay in memory.
const BYTES: usize = 64 * 1024 * 1024;
const TITLE: &str = "Workspace Edit";

struct Change {
    id: u64,
    title: String,
    /// The texts that it changed, by the names that they had then.
    paths: Vec<PathBuf>,
    files: Option<Steps>,
    /// Extensions made it for an operation of Explorer, which has steps of
    /// its own.
    operation: bool,
}

#[derive(Default)]
pub(super) struct Linked {
    /// The text behind a page that has the keyboard, while it takes a step.
    pub behind: Option<Entity<EditorState>>,
    /// What the edit that is being made is called.
    title: Option<String>,
    /// The texts of extensions that it changes too.
    others: Vec<PathBuf>,
    /// What it did to files.
    files: Option<Steps>,
    /// Its id, or 0.
    current: u64,
    /// One text is enough, because the edit goes with an operation.
    along: bool,
    /// The edits that went with the last operation, or 0.
    operation: u64,
    changes: VecDeque<Change>,
    last: u64,
    /// A replacement changes some files at a time. This is the id for all of
    /// them, or 0 before the first.
    joined: Option<u64>,
    /// Others can edit in between.
    joining: bool,
    /// Edits of extensions that come in parts.
    wholes: group::Wholes,
    /// Nothing else starts while a question or a replay is open.
    asking: bool,
    replaying: bool,
    /// The files of this change go back when its texts have.
    after: Option<u64>,
    /// Only an editor in the window can undo a step. These are drawn beside it.
    drawn: Vec<Entity<EditorState>>,
    /// The edit of an extension that goes on in Explorer once these texts are
    /// done, and whether it is Redo.
    rest: Option<(u64, bool)>,
}

impl Linked {
    /// The change that the next one belongs to. It is 0 before the first.
    fn place(&mut self) -> Option<&mut u64> {
        match self.joining {
            true => self.joined.as_mut(),
            false => self.wholes.place(),
        }
    }
}

/// A text or a notebook with the same step on top.
#[derive(Clone)]
enum Place {
    Open(Entity<EditorState>),
    Closed(PathBuf, document::FileContents),
    /// The change creates this file again, before its text comes back.
    Later(PathBuf),
    Book(String),
}

/// Files that keep a change from being taken back everywhere.
#[derive(Default)]
struct Blocked {
    changed: Vec<String>,
    gone: Vec<String>,
    diverged: Vec<String>,
    /// Why a file can't be created, renamed or deleted.
    reason: Option<String>,
}

impl Blocked {
    fn text(&self, undo: bool, title: &str) -> Option<String> {
        let what = if undo { "undo" } else { "redo" };
        let start = format!("Could not {what} '{title}' across all files");
        let mut reasons = vec![];
        if !self.gone.is_empty() {
            let files = self.gone.join(", ");
            reasons.push(format!(
                "The following files have been closed and modified on disk: {files}."
            ));
        }
        if !self.diverged.is_empty() {
            let files = self.diverged.join(", ");
            reasons.push(format!(
                "The following files have been modified in an incompatible way: {files}."
            ));
        }
        if !reasons.is_empty() {
            return Some(format!("{start}. {}", reasons.join(" ")));
        }
        if !self.changed.is_empty() {
            let files = self.changed.join(", ");
            return Some(format!("{start} because changes were made to {files}"));
        }
        let reason = self.reason.as_ref()?;
        Some(format!("{start}. {reason}"))
    }
}

/// What a message calls a file, or the text of an extension.
fn label(path: &Path) -> String {
    let text = crate::remote::label(path);
    match document::scheme(path) {
        Some(scheme) => text[scheme.len() + 1..].to_owned(),
        None => text,
    }
}

impl Workbench {
    /// Name the edit of several files that `make` does.
    pub(super) fn titled<T>(
        &mut self,
        title: Option<String>,
        make: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.linked_undo.title = title;
        let made = make(self);
        let linked = &mut self.linked_undo;
        linked.title = None;
        linked.others.clear();
        linked.current = 0;
        made
    }

    /// Change files and texts of extensions in one step.
    pub(super) fn edit_everywhere(
        &mut self,
        title: Option<String>,
        changes: Vec<host::Change>,
        others: Vec<host::VirtualChange>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.validate_virtual_edits(&others, cx) {
            return false;
        }
        let keys = others.iter().filter_map(|other| {
            let doc = self.virtual_editor(&other.uri);
            let doc = doc.filter(|doc| is_changed(doc, other))?;
            doc.key().map(Path::to_owned)
        });
        self.linked_undo.others = keys.collect();
        self.titled(title, |app| {
            if !app.workspace_edit(changes, w, cx) {
                return false;
            }
            let link = app.linked_undo.current;
            for other in others {
                for tab in app.tabs.iter_mut().filter(|_| link != 0) {
                    if let Tab::Virtual(doc) = tab
                        && doc.uri == other.uri
                        && is_changed(doc, &other)
                    {
                        doc.eol_history.link_step(link);
                    }
                }
                app.virtual_edit(other, w, cx);
            }
            true
        })
    }

    /// The id for the steps of an edit that changes several files, or 0.
    pub(super) fn link_changes(
        &mut self,
        staged: &[(host::Change, Option<document::FileContents>)],
    ) -> u64 {
        let changed = staged.iter().filter_map(|(change, saved)| {
            let new = change.text.replace("\r\n", "\n");
            if let Some(file) = saved {
                return (file.text != new).then(|| change.path.clone());
            }
            let ix = self.text_view_index(&change.path, change.tab_id.as_deref())?;
            if let Tab::Notebook(book) = &self.tabs[ix] {
                let cell = self.text_at(&change.path)?;
                return (cell.text != new).then(|| book.place());
            }
            (self.text_of(ix)?.text != new).then(|| change.path.clone())
        });
        let mut paths: Vec<PathBuf> = vec![];
        for path in changed.collect::<Vec<_>>() {
            // Several cells are in one notebook.
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        self.link(paths, 0)
    }

    /// The same for texts, and for notebooks that have other cells now.
    fn link(&mut self, mut paths: Vec<PathBuf>, books: usize) -> u64 {
        let linked = &mut self.linked_undo;
        let title = linked.title.take();
        paths.append(&mut linked.others);
        let files = linked.files.take();
        let place = linked.place().copied();
        if let Some(id) = place
            && let Some(change) = linked.changes.iter_mut().find(|change| change.id == id)
        {
            paths.retain(|path| !change.paths.contains(path));
            change.paths.extend(paths);
            match (&mut change.files, files) {
                (Some(first), Some(then)) => first.join(then),
                (first, then) => *first = first.take().or(then),
            }
            linked.current = change.id;
            return change.id;
        }
        let least = if place.is_some() || linked.along {
            1
        } else {
            2
        };
        if paths.len() + books < least && files.is_none() {
            linked.current = 0;
            return 0;
        }
        linked.last += 1;
        let last = linked.last;
        if let Some(place) = linked.place() {
            *place = last;
        }
        if linked.changes.len() == MOST {
            linked.changes.pop_front();
        }
        linked.changes.push_back(Change {
            id: linked.last,
            title: title.unwrap_or_else(|| TITLE.into()),
            paths,
            files,
            operation: false,
        });
        let mut bytes = 0;
        let mut newest = linked.changes.iter().rev();
        let kept = newest.position(|change| {
            bytes += change.files.as_ref().map_or(0, Steps::bytes);
            bytes > BYTES
        });
        if let Some(kept) = kept {
            let old = linked.changes.len() - kept;
            linked.changes.drain(..old);
        }
        linked.current = linked.last;
        linked.last
    }

    /// Change the texts of an edit that did this to files before. All of it
    /// is one step.
    pub(super) fn apply_with_files(
        &mut self,
        staged: Vec<(host::Change, Option<document::FileContents>)>,
        operations: Vec<Operation>,
        backups: &[Backup],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !operations.is_empty() {
            self.linked_undo.files = Steps::new(operations, backups);
        }
        self.apply_changes(staged, w, cx);
        let id = self.linked_undo.current;
        let texts = self
            .linked_undo
            .changes
            .back()
            .map(|change| !change.paths.is_empty());
        // Without an editor there is nowhere to undo it.
        if id != 0
            && !self.mark_files(id, false, cx)
            && texts == Some(false)
            && self.linked_undo.place().is_none()
        {
            self.forget_link(id);
        }
    }

    /// Make the edits of extensions that go with an operation of Explorer.
    pub(super) fn along<T>(&mut self, make: impl FnOnce(&mut Self) -> T) -> T {
        self.linked_undo.along = true;
        self.linked_undo.current = 0;
        let made = make(self);
        self.linked_undo.along = false;
        self.linked_undo.operation = std::mem::take(&mut self.linked_undo.current);
        made
    }

    /// The edits that went with an operation are one step with it. Without a
    /// name they stand alone.
    pub(super) fn take_operation(&mut self, title: Option<&str>) -> u64 {
        let id = std::mem::take(&mut self.linked_undo.operation);
        let mut changes = self.linked_undo.changes.iter_mut();
        let Some(change) = changes.find(|change| change.id == id) else {
            return 0;
        };
        if let Some(title) = title {
            change.title = title.to_owned();
            change.operation = true;
            return id;
        }
        if change.paths.len() < 2 {
            self.forget_link(id);
        }
        0
    }

    /// Whether the edits of an operation can go back or forth with it.
    pub(super) fn operation_ready(&self, id: u64, undo: bool, cx: &App) -> bool {
        let mut changes = self.linked_undo.changes.iter();
        !self.linked_undo.asking
            && changes.any(|change| change.id == id)
            && self.linked_ready(id, undo, cx).is_ok()
    }

    /// The operation is done, and its texts follow.
    pub(super) fn replay_operation(
        &mut self,
        id: u64,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.linked_ready(id, undo, cx) {
            Ok(places) => self.replay_linked(places, id, None, undo, w, cx),
            Err(blocked) => self.part_linked(id, &blocked, undo, cx),
        }
    }

    /// Go on with an edit in Explorer once these texts are done. `false` means
    /// that there are none.
    pub(super) fn after_texts(&mut self, group: u64, redo: bool) -> bool {
        let waits = self.linked_undo.asking;
        if waits {
            self.linked_undo.rest = Some((group, redo));
        }
        waits
    }

    /// Edits until the end are one change, although they come one by one.
    pub(super) fn join_changes(&mut self) {
        self.linked_undo.joined = Some(0);
    }

    /// One of the edits that belong together.
    pub(super) fn joining<T>(&mut self, make: impl FnOnce(&mut Self) -> T) -> T {
        self.linked_undo.joining = true;
        let made = make(self);
        self.linked_undo.joining = false;
        made
    }

    pub(super) fn end_joined(&mut self) {
        let id = self.linked_undo.joined.take();
        let changes = &mut self.linked_undo.changes;
        changes.retain(|change| Some(change.id) != id || change.paths.len() > 1);
    }

    /// Every text of a change, if it is the next step in all of them.
    fn linked_places(&self, id: u64, undo: bool, cx: &App) -> Result<Vec<Place>, Blocked> {
        let mut blocked = Blocked::default();
        let mut places = vec![];
        let mut found = HashSet::new();
        // A file that was only renamed has no text of the change. The same
        // goes for a notebook that only has other cells.
        let mut others = 0;
        for tab in &self.tabs {
            let (path, ready, place) = match tab {
                Tab::Linked(_) | Tab::Twin(_) => continue,
                Tab::Notebook(book) if book.has_link(id) => {
                    others += usize::from(!book.has_linked_text(id));
                    (
                        book.place(),
                        book.link(undo, cx) == Some((id, true)),
                        Place::Book(book.id.clone()),
                    )
                }
                tab => {
                    let doc = tab.text().filter(|doc| doc.eol_history.has_link(id));
                    let Some((doc, path)) = doc.and_then(|doc| Some((doc, doc.key()?))) else {
                        continue;
                    };
                    others += usize::from(doc.eol_history.has_file_step(id));
                    let state = doc.editor.read(cx);
                    let ready = doc.eol_history.link(undo) == Some(id)
                        && state.value() == doc.text
                        && state.is_editable()
                        && !state.is_composing();
                    (path.to_owned(), ready, Place::Open(doc.editor.clone()))
                }
            };
            match ready {
                true => places.push(place),
                false => blocked.changed.push(label(&path)),
            }
            found.insert(path);
        }
        let change = self.linked_undo.changes.iter().find(|c| c.id == id);
        let steps = change.and_then(|change| change.files.as_ref());
        for (path, history) in self.kept_links(id) {
            found.insert(path.to_path_buf());
            others += usize::from(history.has_file_step(id));
            let top = history.link(undo) == Some(id);
            if steps.is_some_and(|steps| steps.creates(path, undo)) && !path.exists() {
                match top {
                    true => places.push(Place::Later(path.to_path_buf())),
                    false => blocked.changed.push(label(path)),
                }
                continue;
            }
            let fallback = self.settings.default_encoding(Some(path)).encoding;
            let file = document::read_as(path, None, fallback).ok();
            match file.filter(|file| self.keeps_undo_of(path, file, cx)) {
                Some(file) if top => places.push(Place::Closed(path.to_path_buf(), file)),
                Some(_) => blocked.changed.push(label(path)),
                None => blocked.gone.push(label(path)),
            }
        }
        let paths = change.map_or(&[][..], |change| &change.paths);
        // A file that was renamed since then counts under its new name.
        let lost = (paths.len() + others).saturating_sub(found.len());
        for path in (paths.iter().filter(|path| !found.contains(*path))).take(lost) {
            let list = match self.key_index(path) {
                Some(_) => &mut blocked.diverged,
                None => &mut blocked.gone,
            };
            list.push(label(path));
        }
        match blocked.text(undo, "") {
            Some(_) => Err(blocked),
            None => Ok(places),
        }
    }

    /// The same, if its files can go back or forth as well.
    fn linked_ready(&self, id: u64, undo: bool, cx: &App) -> Result<Vec<Place>, Blocked> {
        let places = self.linked_places(id, undo, cx)?;
        let change = self.linked_undo.changes.iter().find(|c| c.id == id);
        let Some(steps) = change.and_then(|change| change.files.as_ref()) else {
            return Ok(places);
        };
        // The file of a notebook has to be the one that the edit left.
        let texts = (places.iter()).filter(|place| !matches!(place, Place::Book(_)));
        let texts = texts.filter_map(|place| self.name_of_place(place));
        let texts = texts.collect();
        match self.check_files(steps, undo, &texts, cx) {
            Ok(()) => Ok(places),
            Err(obstacle) => {
                let mut blocked = Blocked::default();
                match obstacle {
                    Obstacle::Changed(path) => blocked.changed.push(label(&path)),
                    Obstacle::Reason(text) => blocked.reason = Some(text),
                }
                Err(blocked)
            }
        }
    }

    fn name_of_place(&self, place: &Place) -> Option<PathBuf> {
        match place {
            Place::Closed(path, _) | Place::Later(path) => Some(path.clone()),
            Place::Book(id) => match &self.tabs[self.notebook_by_id(id)?] {
                Tab::Notebook(book) => Some(book.place()),
                _ => None,
            },
            Place::Open(editor) => self.text_in(editor.entity_id())?.key().map(Path::to_owned),
        }
    }

    /// How many files a change concerns, with those that it renames.
    fn linked_count(&self, steps: Option<&Steps>, undo: bool, places: &[Place]) -> usize {
        let names = places.iter().filter_map(|place| self.name_of_place(place));
        let mut names: HashSet<_> = names.collect();
        if let Some(steps) = steps {
            names.extend(steps.touched(undo).into_iter().map(Path::to_owned));
        }
        names.len()
    }

    /// Undo or redo the next step of a tab in all files that it changed.
    /// `false` means that it is a step of this file alone.
    pub(super) fn replays_linked(
        &mut self,
        ix: usize,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Whether the file has nothing but another name.
        let mut bare = false;
        let (id, here) = match self.tabs.get(ix) {
            Some(Tab::Notebook(book)) => match book.link(undo, cx) {
                Some((id, _)) => (id, Place::Book(book.id.clone())),
                None => return false,
            },
            Some(Tab::Linked(_) | Tab::Twin(_)) | None => return false,
            Some(tab) => {
                let Some(doc) = tab.text() else {
                    return false;
                };
                let Some(id) = doc.eol_history.link(undo) else {
                    return false;
                };
                bare = doc.eol_history.is_file_step(undo);
                (id, Place::Open(doc.editor.clone()))
            }
        };
        let linked = &self.linked_undo;
        let Some(change) = linked.changes.iter().find(|change| change.id == id) else {
            return false;
        };
        if linked.asking {
            return true;
        }
        let title = change.title.clone();
        if change.operation && self.undoes_operation(id, undo, w, cx) {
            return true;
        }
        let places = match self.linked_ready(id, undo, cx) {
            Ok(places) => places,
            Err(blocked) => {
                self.part_linked(id, &blocked, undo, cx);
                return bare;
            }
        };
        let mut changes = self.linked_undo.changes.iter();
        let Some(change) = changes.find(|change| change.id == id) else {
            return false;
        };
        let steps = change.files.as_ref();
        let count = self.linked_count(steps, undo, &places);
        // Nothing else of the change can be left out.
        if !undo || count < 2 || change.paths.is_empty() {
            self.replay_linked(places, id, Some(here), undo, w, cx);
            return true;
        }
        let detail = steps.map(|_| "Files that were created, renamed or deleted go back too.");
        let mut answers = vec![gpui::PromptButton::new(format!("Undo in {count} Files"))];
        if !bare {
            answers.push(gpui::PromptButton::new("Undo this File"));
        }
        answers.push(gpui::PromptButton::cancel("Cancel"));
        self.linked_undo.asking = true;
        let answer = w.ask(
            gpui::PromptLevel::Info,
            &format!("Would you like to undo '{title}' across all files?"),
            detail,
            &answers,
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.linked_undo.asking = false;
                match answer {
                    // A file can have changed while the question was open.
                    Ok(0) => match app.linked_ready(id, undo, cx) {
                        Ok(places) => app.replay_linked(places, id, Some(here), undo, w, cx),
                        Err(blocked) => {
                            app.part_linked(id, &blocked, undo, cx);
                            app.replay_here(here, undo, w, cx);
                        }
                    },
                    Ok(1) if !bare => {
                        app.forget_link(id);
                        app.replay_here(here, undo, w, cx);
                    }
                    _ => {}
                }
            });
        })
        .detach();
        true
    }

    /// From now on every file has a step of its own.
    fn forget_link(&mut self, id: u64) {
        self.linked_undo.changes.retain(|change| change.id != id);
    }

    fn step_title(&self, id: u64) -> &str {
        let mut changes = self.linked_undo.changes.iter();
        let change = changes.find(|change| change.id == id);
        change.map_or(TITLE, |change| &change.title)
    }

    fn part_linked(&mut self, id: u64, blocked: &Blocked, undo: bool, cx: &mut Context<Self>) {
        if let Some(text) = blocked.text(undo, self.step_title(id)) {
            self.message("warn", text, cx);
        }
        self.forget_link(id);
    }

    /// The texts are ready, but something happened to a file.
    fn files_failed(&mut self, id: u64, error: &anyhow::Error, undo: bool, cx: &mut Context<Self>) {
        let blocked = Blocked {
            reason: Some(format!("{error:#}")),
            ..Default::default()
        };
        self.part_linked(id, &blocked, undo, cx);
    }

    /// Undo a step in one editor, after the workbench is free.
    fn replay_here(&mut self, here: Place, undo: bool, w: &mut Window, cx: &mut Context<Self>) {
        match here {
            Place::Book(id) => {
                if let Some(ix) = self.notebook_by_id(&id) {
                    self.replay_cells(ix, undo, w, cx);
                }
            }
            Place::Open(editor) => w.defer(cx, move |w, cx| {
                editor.focus_handle(cx).focus(w, cx);
                dispatch(&editor, undo, w, cx);
            }),
            Place::Closed(..) | Place::Later(_) => {}
        }
    }

    fn replay_linked(
        &mut self,
        mut places: Vec<Place>,
        id: u64,
        here: Option<Place>,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !undo {
            if let Err(error) = self.run_files(id, undo, w, cx) {
                return self.files_failed(id, &error, undo, cx);
            }
            places = match self.linked_places(id, undo, cx) {
                Ok(places) => places,
                Err(blocked) => return self.part_linked(id, &blocked, undo, cx),
            };
        }
        let (mut steps, mut editors) = (VecDeque::new(), vec![]);
        for place in places {
            let editor = match place {
                Place::Later(_) => continue,
                Place::Book(_) => {
                    steps.push_back(place);
                    continue;
                }
                Place::Open(editor) => editor,
                Place::Closed(path, file) => {
                    let ix = self.add_doc(Some(path), file, w, cx);
                    let Some(editor) = self.tabs[ix].editor() else {
                        continue;
                    };
                    editor.clone()
                }
            };
            let ix = self.text_editor_index(&editor);
            if let Some((_, history)) = ix.and_then(|ix| self.tabs[ix].eol_state())
                && history.is_file_step(undo)
            {
                history.replay(undo);
                continue;
            }
            steps.push_back(Place::Open(editor.clone()));
            editors.push(editor);
        }
        self.sync_tabs();
        let hidden = (editors.iter()).filter(|editor| !editor.focus_handle(cx).is_rendered(w));
        self.linked_undo.drawn = hidden.cloned().collect();
        self.linked_undo.asking = true;
        self.linked_undo.after = undo.then_some(id);
        cx.notify();
        let app = cx.weak_entity();
        w.defer(cx, move |w, cx| {
            w.draw(cx).clear(cx);
            let ready = (editors.iter()).all(|editor| editor.focus_handle(cx).is_rendered(w));
            if ready {
                return replay_next(app, steps, id, undo, false, w, cx);
            }
            let _ = app.update(cx, |app, cx| {
                app.linked_undo.after = None;
                app.finish_linked(w, cx);
                app.forget_link(id);
                if let Some(here) = here {
                    app.replay_here(here, undo, w, cx);
                }
            });
        });
    }

    fn finish_linked(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.linked_undo.drawn.clear();
        self.linked_undo.asking = false;
        if let Some(id) = self.linked_undo.after.take()
            && let Err(error) = self.run_files(id, true, w, cx)
        {
            self.files_failed(id, &error, true, cx);
        }
        cx.notify();
        let Some((group, redo)) = self.linked_undo.rest.take() else {
            return;
        };
        let app = cx.weak_entity();
        w.defer(cx, move |w, cx| {
            // The next texts ask which editors the window shows, and those
            // that were drawn beside it don't count.
            w.draw(cx).clear(cx);
            let _ = app.update(cx, |app, cx| app.go_on_in_explorer(group, redo, w, cx));
        });
    }

    /// Whether the action is one of a change in several files.
    pub(super) fn is_replaying_linked(&self) -> bool {
        self.linked_undo.replaying
    }

    /// Tell an editor to undo its step. The answer is whether it still has to.
    /// `again` is after such a step, and only does another one of the change.
    fn begin_linked(
        &mut self,
        place: &Place,
        id: u64,
        undo: bool,
        again: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = match place {
            Place::Open(editor) => editor,
            Place::Book(id) => {
                if let Some(ix) = self.notebook_by_id(id) {
                    self.replay_cells(ix, undo, w, cx);
                }
                return false;
            }
            Place::Closed(..) | Place::Later(_) => return false,
        };
        let Some(ix) = self.text_editor_index(editor) else {
            return false;
        };
        if again {
            let history = self.tabs[ix].eol_state().map(|(_, history)| history);
            // It is still pending if the editor had nothing to do.
            if history.is_none_or(|it| it.pending() || it.link(undo) != Some(id)) {
                return false;
            }
        }
        self.before_replay(editor, undo, w, cx);
        let history = self.tabs[ix].eol_state().map(|(_, history)| history);
        // A linked step always has text, which the editor puts back.
        let goes = history.is_some_and(|history| !history.replay(undo));
        self.linked_undo.replaying = goes;
        goes
    }

    /// The editors that undo a step while their tab is not in front.
    pub(super) fn linked_editors(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let hidden = &self.linked_undo.drawn;
        if hidden.is_empty() {
            return None;
        }
        let shown = self.tabs.get(self.active).and_then(Tab::editor);
        let size = shown.map(|editor| editor.read(cx).input_bounds().size);
        let size = size.filter(|size| size.width > px(0.));
        let size = size.unwrap_or_else(|| w.viewport_size());
        let docs = self.tabs.iter().filter_map(Tab::text);
        let docs: Vec<_> = docs.filter(|doc| hidden.contains(&doc.editor)).collect();
        let editors = docs.into_iter().map(|doc| {
            let path = doc.path.as_deref();
            self.source_editor_content(&doc.editor, path, doc.language(), Some(doc), false, cx)
        });
        let editors: Vec<_> = editors.collect();
        Some(
            div().absolute().left(w.viewport_size().width).children(
                (editors.into_iter())
                    .map(|editor| div().absolute().w(size.width).h(size.height).child(editor)),
            ),
        )
    }
}

/// Whether an edit gives the text of an extension another content.
fn is_changed(doc: &Document, edit: &host::VirtualChange) -> bool {
    edit.reload.is_none() && doc.text != edit.text.replace("\r\n", "\n")
}

fn dispatch(editor: &Entity<EditorState>, undo: bool, w: &mut Window, cx: &mut App) {
    let focus = editor.focus_handle(cx);
    match undo {
        true => focus.dispatch_action(&Undo, w, cx),
        false => focus.dispatch_action(&Redo, w, cx),
    }
}

/// One text after the other, because each reports its change on its own.
fn replay_next(
    app: gpui::WeakEntity<Workbench>,
    mut steps: VecDeque<Place>,
    id: u64,
    undo: bool,
    again: bool,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(step) = steps.pop_front() else {
        let _ = app.update(cx, |app, cx| app.finish_linked(w, cx));
        return;
    };
    let goes = app.update(cx, |app, cx| {
        app.begin_linked(&step, id, undo, again, w, cx)
    });
    let goes = goes.unwrap_or_default();
    if goes && let Place::Open(editor) = &step {
        dispatch(editor, undo, w, cx);
        let _ = app.update(cx, |app, _| app.linked_undo.replaying = false);
        // The parts of an edit can change one text several times. The history
        // of this text hears of its change before the next turn.
        steps.push_front(step);
    }
    w.defer(cx, move |w, cx| {
        replay_next(app, steps, id, undo, goes, w, cx)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_of_an_extension_is_named_by_its_path() {
        assert_eq!(label(Path::new("memfs:/a/b.txt")), "/a/b.txt");
        assert_eq!(label(Path::new("a/b.txt")), "a/b.txt");
    }

    #[test]
    fn says_why_a_change_cannot_be_taken_back_everywhere() {
        let mut blocked = Blocked::default();
        assert_eq!(blocked.text(true, "Rename"), None);
        blocked.changed = vec!["a.js".into(), "b.js".into()];
        assert_eq!(
            blocked.text(false, "Rename").unwrap(),
            "Could not redo 'Rename' across all files because changes were made to a.js, b.js"
        );
        blocked.reason = Some("“old.js” already exists.".into());
        assert!(
            blocked
                .text(false, "Rename")
                .unwrap()
                .ends_with("a.js, b.js")
        );
        blocked.changed.clear();
        assert_eq!(
            blocked.text(true, "Rename").unwrap(),
            "Could not undo 'Rename' across all files. “old.js” already exists."
        );
        blocked.gone = vec!["c.js".into()];
        blocked.diverged = vec!["d.js".into()];
        assert_eq!(
            blocked.text(true, "Rename").unwrap(),
            "Could not undo 'Rename' across all files. The following files have been closed and \
             modified on disk: c.js. The following files have been modified in an incompatible \
             way: d.js."
        );
    }
}
