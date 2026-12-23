//! A change in several files is one step. Undo in one of them asks whether to
//! take it back in all of them, and Redo does it again everywhere.
use super::*;
use gpui::{App, Div, div, px};
use gpui_kit::component::input::{Redo, Undo};
use std::collections::HashSet;

/// How many of these changes can be taken back as one.
const MOST: usize = 100;
const TITLE: &str = "Workspace Edit";

struct Change {
    id: u64,
    title: String,
    paths: Vec<PathBuf>,
}

#[derive(Default)]
pub(super) struct Linked {
    /// What the edit that is being made is called.
    title: Option<String>,
    changes: VecDeque<Change>,
    last: u64,
    /// A replacement changes some files at a time. This is the id for all of
    /// them, or 0 before the first.
    joined: Option<u64>,
    /// Others can edit in between.
    joining: bool,
    /// Nothing else starts while a question or a replay is open.
    asking: bool,
    replaying: bool,
    /// Only an editor in the window can undo a step. These are drawn beside it.
    drawn: Vec<Entity<EditorState>>,
}

/// A file with the same step on top.
enum Place {
    Open(Entity<EditorState>),
    Closed(PathBuf, document::FileContents),
}

/// Files that keep a change from being taken back everywhere.
#[derive(Default)]
struct Blocked {
    changed: Vec<String>,
    gone: Vec<String>,
    diverged: Vec<String>,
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
        (!self.changed.is_empty()).then(|| {
            let files = self.changed.join(", ");
            format!("{start} because changes were made to {files}")
        })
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
        self.linked_undo.title = None;
        made
    }

    /// The id for the steps of an edit that changes several files, or 0.
    pub(super) fn link_changes(
        &mut self,
        staged: &[(host::Change, Option<document::FileContents>)],
    ) -> u64 {
        let title = self.linked_undo.title.take();
        let changes = staged.iter().filter(|(change, saved)| {
            let new = change.text.replace("\r\n", "\n");
            match saved {
                Some(file) => file.text != new,
                None => (self.text_view_index(&change.path, change.tab_id.as_deref()))
                    .and_then(|ix| self.model_index(ix))
                    .and_then(|ix| self.tabs[ix].doc())
                    .is_some_and(|doc| doc.text != new),
            }
        });
        let paths: Vec<_> = changes.map(|(change, _)| change.path.clone()).collect();
        let linked = &mut self.linked_undo;
        let joins = linked.joining && linked.joined.is_some();
        if joins
            && let Some(change) =
                (linked.changes.iter_mut()).find(|change| Some(change.id) == linked.joined)
        {
            change.paths.extend(paths);
            return change.id;
        }
        if paths.len() < if joins { 1 } else { 2 } {
            return 0;
        }
        linked.last += 1;
        if joins {
            linked.joined = Some(linked.last);
        }
        if linked.changes.len() == MOST {
            linked.changes.pop_front();
        }
        linked.changes.push_back(Change {
            id: linked.last,
            title: title.unwrap_or_else(|| TITLE.into()),
            paths,
        });
        linked.last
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

    /// Every file of a change, if it is the next step in all of them.
    fn linked_places(&self, id: u64, undo: bool, cx: &App) -> Result<Vec<Place>, Blocked> {
        let mut blocked = Blocked::default();
        let mut places = vec![];
        let mut found = HashSet::new();
        for (ix, tab) in self.tabs.iter().enumerate() {
            let Some(doc) = tab.doc().filter(|doc| doc.eol_history.has_link(id)) else {
                continue;
            };
            let Some(path) = &doc.path else {
                continue;
            };
            found.insert(path.clone());
            let state = doc.editor.read(cx);
            let ready = doc.eol_history.link(undo) == Some(id)
                && !self.detached_tab(ix)
                && state.value() == doc.text
                && state.is_editable()
                && !state.is_composing();
            match ready {
                true => places.push(Place::Open(doc.editor.clone())),
                false => blocked.changed.push(path.display().to_string()),
            }
        }
        for (path, top) in self.kept_links(id, undo) {
            found.insert(path.to_path_buf());
            let fallback = self.settings.default_encoding(Some(path)).encoding;
            let file = document::read_as(path, None, fallback).ok();
            match file.filter(|file| self.keeps_undo_of(path, file, cx)) {
                Some(file) if top => places.push(Place::Closed(path.to_path_buf(), file)),
                Some(_) => blocked.changed.push(path.display().to_string()),
                None => blocked.gone.push(path.display().to_string()),
            }
        }
        let change = self.linked_undo.changes.iter().find(|c| c.id == id);
        let paths = change.map_or(&[][..], |change| &change.paths);
        // A file that was renamed since then counts under its new name.
        let lost = paths.len().saturating_sub(found.len());
        for path in (paths.iter().filter(|path| !found.contains(*path))).take(lost) {
            let list = match self.index(path) {
                Some(_) => &mut blocked.diverged,
                None => &mut blocked.gone,
            };
            list.push(path.display().to_string());
        }
        match blocked.text(undo, "") {
            Some(_) => Err(blocked),
            None => Ok(places),
        }
    }

    /// Undo or redo the next step of an editor in all files that it changed.
    /// `false` means that it is a step of this file alone.
    pub(super) fn replays_linked(
        &mut self,
        ix: usize,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(doc) = self.tabs[ix].doc() else {
            return false;
        };
        let Some(id) = doc.eol_history.link(undo) else {
            return false;
        };
        let linked = &self.linked_undo;
        let Some(change) = linked.changes.iter().find(|change| change.id == id) else {
            return false;
        };
        if linked.asking {
            return true;
        }
        let (editor, title) = (doc.editor.clone(), change.title.clone());
        let places = match self.linked_places(id, undo, cx) {
            Ok(places) => places,
            Err(blocked) => {
                self.part_linked(id, &blocked, undo, cx);
                return false;
            }
        };
        if !undo {
            self.replay_linked(places, id, editor, undo, w, cx);
            return true;
        }
        self.linked_undo.asking = true;
        let answer = w.prompt(
            gpui::PromptLevel::Info,
            &format!("Would you like to undo '{title}' across all files?"),
            None,
            &[
                gpui::PromptButton::new(format!("Undo in {} Files", places.len())),
                gpui::PromptButton::new("Undo this File"),
                gpui::PromptButton::cancel("Cancel"),
            ],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.linked_undo.asking = false;
                match answer {
                    // A file can have changed while the question was open.
                    Ok(0) => match app.linked_places(id, undo, cx) {
                        Ok(places) => app.replay_linked(places, id, editor, undo, w, cx),
                        Err(blocked) => {
                            app.part_linked(id, &blocked, undo, cx);
                            replay_here(&editor, undo, w, cx);
                        }
                    },
                    Ok(1) => {
                        app.forget_link(id);
                        replay_here(&editor, undo, w, cx);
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

    fn part_linked(&mut self, id: u64, blocked: &Blocked, undo: bool, cx: &mut Context<Self>) {
        let changes = &self.linked_undo.changes;
        let title = changes.iter().find(|change| change.id == id);
        let title = title.map_or(TITLE, |change| &change.title);
        if let Some(text) = blocked.text(undo, title) {
            self.message("warn", text, cx);
        }
        self.forget_link(id);
    }

    fn replay_linked(
        &mut self,
        places: Vec<Place>,
        id: u64,
        here: Entity<EditorState>,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut editors = vec![];
        for place in places {
            match place {
                Place::Open(editor) => editors.push(editor),
                Place::Closed(path, file) => {
                    let ix = self.add_doc(Some(path), file, w, cx);
                    editors.extend(self.tabs[ix].editor().cloned());
                }
            }
        }
        self.sync_tabs();
        let hidden = (editors.iter()).filter(|editor| !editor.focus_handle(cx).is_rendered(w));
        self.linked_undo.drawn = hidden.cloned().collect();
        self.linked_undo.asking = true;
        cx.notify();
        let app = cx.weak_entity();
        w.defer(cx, move |w, cx| {
            w.draw(cx).clear(cx);
            let ready = (editors.iter()).all(|editor| editor.focus_handle(cx).is_rendered(w));
            if ready {
                return replay_next(app, editors.into(), undo, w, cx);
            }
            let _ = app.update(cx, |app, cx| {
                app.finish_linked(cx);
                app.forget_link(id);
                replay_here(&here, undo, w, cx);
            });
        });
    }

    fn finish_linked(&mut self, cx: &mut Context<Self>) {
        self.linked_undo.drawn.clear();
        self.linked_undo.asking = false;
        cx.notify();
    }

    /// Whether the action is one of a change in several files.
    pub(super) fn is_replaying_linked(&self) -> bool {
        self.linked_undo.replaying
    }

    /// Tell an editor to undo its step. The answer is whether it still has to.
    fn begin_linked(
        &mut self,
        editor: &Entity<EditorState>,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.editor_index(editor) else {
            return false;
        };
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
        let docs = self.tabs.iter().filter_map(Tab::doc);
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

fn dispatch(editor: &Entity<EditorState>, undo: bool, w: &mut Window, cx: &mut App) {
    let focus = editor.focus_handle(cx);
    match undo {
        true => focus.dispatch_action(&Undo, w, cx),
        false => focus.dispatch_action(&Redo, w, cx),
    }
}

/// Undo a step in one editor, after the workbench is free.
fn replay_here(editor: &Entity<EditorState>, undo: bool, w: &mut Window, cx: &mut App) {
    let editor = editor.clone();
    w.defer(cx, move |w, cx| {
        editor.focus_handle(cx).focus(w, cx);
        dispatch(&editor, undo, w, cx);
    });
}

/// One file after the other, because each reports its change on its own.
fn replay_next(
    app: gpui::WeakEntity<Workbench>,
    mut editors: VecDeque<Entity<EditorState>>,
    undo: bool,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(editor) = editors.pop_front() else {
        let _ = app.update(cx, |app, cx| app.finish_linked(cx));
        return;
    };
    let goes = app.update(cx, |app, cx| app.begin_linked(&editor, undo, w, cx));
    if goes.unwrap_or_default() {
        dispatch(&editor, undo, w, cx);
        let _ = app.update(cx, |app, _| app.linked_undo.replaying = false);
    }
    w.defer(cx, move |w, cx| replay_next(app, editors, undo, w, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_why_a_change_cannot_be_taken_back_everywhere() {
        let mut blocked = Blocked::default();
        assert_eq!(blocked.text(true, "Rename"), None);
        blocked.changed = vec!["a.js".into(), "b.js".into()];
        assert_eq!(
            blocked.text(false, "Rename").unwrap(),
            "Could not redo 'Rename' across all files because changes were made to a.js, b.js"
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
