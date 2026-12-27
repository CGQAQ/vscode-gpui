//! Merge inputs are immutable file or index snapshots. The editable result is a
//! regular, untitled GPUI document, so typing, undo and cancellation have
//! no effects on the conflicted file until completion is confirmed.
mod actions;
mod align;
mod closing;
mod commands;
mod complete;
mod finding;
mod heights;
mod ignored;
pub(in crate::workbench) mod kept;
mod layout;
mod local;
mod model;
pub(in crate::workbench) mod offer;
pub(in crate::workbench) mod options;
mod paint;
mod panes;
#[cfg(feature = "smoke")]
mod probe;
mod rename;
pub(in crate::workbench) mod sizes;
#[cfg(test)]
mod tests;
mod view;
use super::*;
use crate::document::{Encoding, FileContents};
use crate::workbench::diff::Hunk;
use actions::Act;
use align::{BASE as BASE_PANE, RESULT};
pub(in crate::workbench) use closing::Leaving;
pub(crate) use commands::key_context;
pub(in crate::workbench) use commands::*;
use gpui::EntityId;
use gpui_kit::component::input::RopeExt;
use layout::Layout;
use model::{Model, SIDES, State};
use panes::Panes;
use repository::partial::merge::{Draft, MergeReview, Resolution, Side, markers};
use std::{rc::Rc, sync::Arc};

enum Review {
    Git(Box<MergeReview>),
    Local(Box<local::Local>),
}

impl Review {
    fn git(&self) -> Option<&MergeReview> {
        match self {
            Self::Git(review) => Some(review),
            Self::Local(_) => None,
        }
    }

    fn path(&self) -> &Path {
        match self {
            Self::Git(review) => review.path(),
            Self::Local(review) => review.path(),
        }
    }

    fn marker_size(&self) -> usize {
        match self {
            Self::Git(review) => review.marker_size,
            Self::Local(_) => 7,
        }
    }
}

/// What a merge starts with. Reading and comparing it takes a moment.
struct Start {
    model: Model,
    /// The result before anybody has changed it.
    draft: FileContents,
    /// Which one is on the left and on the right.
    sides: [Side; 2],
    titles: [String; 2],
    details: [String; 2],
}

/// The first text of a result, with the encoding and line ends of a file.
fn draft(text: &str, style: &FileContents) -> FileContents {
    let raw = document::serialized(text, style, style.crlf, style.format());
    let mut draft = FileContents::from_disk(raw, Encoding::Utf8, None);
    draft.crlf = style.crlf;
    draft
}

fn normal(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.replace("\r\n", "\n")
}

impl Start {
    fn git(review: &MergeReview, advanced: bool) -> anyhow::Result<Self> {
        let [base, current, incoming] = review.inputs()?;
        // The changes that come from elsewhere are on the left.
        let sides = if review.rebasing() {
            [Side::Current, Side::Incoming]
        } else {
            [Side::Incoming, Side::Current]
        };
        let input = |side| {
            let text = match side {
                Side::Current => &current,
                Side::Incoming => &incoming,
            };
            normal(text.as_deref().unwrap_or_default())
        };
        let base = normal(&base.unwrap_or_default());
        let mut model = Model::with(base, sides.map(input), advanced);
        let style = FileContents::from_disk(review.original().to_owned(), Encoding::Utf8, None);
        let marker = "<".repeat(review.marker_size);
        let deleted = review.deleted().is_some();
        // Somebody may have worked on a file without markers.
        if deleted || !style.text.lines().any(|line| line.starts_with(&marker)) {
            model.open(style.text.to_string());
        }
        if deleted {
            // Whether to keep the file is the only question.
            for ix in 0..model.blocks.len() {
                model.mark(ix, [true; 2]);
            }
        }
        Ok(Self {
            draft: draft(model.result.raw(), &style),
            model,
            sides,
            titles: sides.map(|side| match side {
                Side::Current => "Current".into(),
                Side::Incoming if review.is_stash() => "Stashed Changes".into(),
                Side::Incoming => "Incoming".into(),
            }),
            details: sides.map(|side| {
                let state = match review.side(side) {
                    Resolution::Delete => Some("Deleted"),
                    Resolution::Keep { executable: true } => Some("Executable"),
                    Resolution::Keep { .. } => review.needs_choice().then_some("Regular"),
                };
                let parts = [review.commit(side), state.map(str::to_owned)];
                parts.into_iter().flatten().collect::<Vec<_>>().join(" • ")
            }),
        })
    }
}

pub(in crate::workbench) struct MergeEditor {
    review: Arc<Review>,
    choice: Option<Side>,
    sides: [Side; 2],
    titles: Rc<[String; 2]>,
    details: [String; 2],
    layout: Layout,
    panes: Panes,
    /// The place that a command has chosen, until the cursor moves.
    picked: Option<usize>,
    /// Compares the result with the base again after a change.
    compare: Option<Task<()>>,
    /// Compares everything again after a change of the settings.
    rebuild: Option<Task<()>>,
}

impl MergeEditor {
    pub(super) fn in_project(&self, project: &workspace::Project) -> bool {
        match self.review.as_ref() {
            Review::Local(_) => true,
            Review::Git(review) => project
                .folders
                .iter()
                .any(|folder| folder.path == review.root()),
        }
    }

    pub(in crate::workbench) fn is_local(&self) -> bool {
        matches!(self.review.as_ref(), Review::Local(_))
    }

    fn model(&self) -> &Model {
        &self.panes.sight.model
    }

    /// The merge has the number of its result.
    fn key(&self) -> u64 {
        self.panes.editors[RESULT].entity_id().as_u64()
    }

    /// Whether the side is on the left or on the right.
    fn side(&self, side: Side) -> usize {
        usize::from(self.sides[0] != side)
    }

    fn deleting(&self) -> bool {
        self.review
            .git()
            .is_some_and(|git| git.resolve(self.choice) == Some(Resolution::Delete))
    }

    /// Whether it is clear what happens to the file and its mode.
    fn has_choice(&self) -> bool {
        let git = self.review.git();
        git.is_none_or(|git| git.resolve(self.choice).is_some())
    }

    /// Where a text is in Git, as extensions know it.
    fn in_git(&self, side: usize) -> &'static str {
        match self.sides[side] {
            Side::Current => "code-gpui-merge-left:",
            Side::Incoming => "code-gpui-merge-right:",
        }
    }

    /// The addresses of the base, the left side, the right side and the result.
    pub(in crate::workbench) fn addresses(&self) -> Option<[String; 4]> {
        let address = |path: &Path| crate::address::of(path);
        let path = self.review.path();
        let result = address(path)?;
        let [base, left, right] = match self.review.as_ref() {
            Review::Local(review) => review.sources().map(address),
            Review::Git(_) => ["code-gpui-merge-base:", self.in_git(0), self.in_git(1)]
                .map(|scheme| crate::address::with(scheme, path)),
        };
        Some([base?, left?, right?, result])
    }

    /// Its editors on the screen that only show a text: the name and the
    /// address of each one.
    pub(in crate::workbench) fn inputs(
        &self,
    ) -> impl Iterator<Item = (&'static str, String, &Entity<EditorState>)> {
        let [first, second, _, base] = &self.panes.editors;
        let addresses = self.addresses();
        let texts = addresses.map(|[own, left, right, _]| {
            let own = self.layout.show_base.then_some(("base", own, base));
            [
                Some(("left", left, first)),
                Some(("right", right, second)),
                own,
            ]
        });
        texts.into_iter().flatten().flatten()
    }

    /// The editor with this number, unless it has the result.
    pub(in crate::workbench) fn input(&self, id: EntityId) -> Option<&Entity<EditorState>> {
        let [first, second, _, base] = &self.panes.editors;
        let mut inputs = [first, second, base].into_iter();
        inputs.find(|editor| editor.entity_id() == id)
    }

    pub(in crate::workbench) fn path(&self) -> &Path {
        self.review.path()
    }

    /// The place that commands work with.
    fn active(&self) -> Option<usize> {
        let count = self.model().blocks.len();
        let panes = &self.panes;
        (self.picked.filter(|ix| *ix < count))
            .or_else(|| panes.sight.at(panes.last.get(), panes.line.get()))
    }

    fn refresh(&mut self, cx: &mut gpui::App) {
        self.panes.refresh(self.layout, cx);
    }

    /// The commands work with this editor from now on.
    fn use_editor(&mut self, ix: usize, cx: &gpui::App) {
        self.panes.last.set(ix);
        self.panes.keep_line(cx);
        self.picked = None;
    }
}

impl Workbench {
    pub(in crate::workbench) fn merge_for(&self, doc: &Document) -> Option<&MergeEditor> {
        if doc.path.is_some() {
            return None;
        }
        self.git_merges.get(&doc.editor.entity_id().as_u64())
    }

    /// The merge that has this editor for one of its texts, not the result.
    pub(in crate::workbench) fn merge_with(&self, editor: EntityId) -> Option<&MergeEditor> {
        let mut merges = self.git_merges.values();
        merges.find(|merge| merge.input(editor).is_some())
    }

    /// What one of the texts of a merge is: "Incoming, main.rs"
    pub(in crate::workbench) fn merge_words(&self, editor: &Entity<EditorState>) -> Option<String> {
        let place = |merge: &MergeEditor| merge.panes.editors.iter().position(|e| e == editor);
        let mut merges = self.git_merges.values();
        let (merge, ix) = merges.find_map(|merge| Some((merge, place(merge)?)))?;
        let title = match ix {
            RESULT => "Result",
            _ => merge.titles.get(ix).map_or("Base", |title| title),
        };
        let file = name(merge.review.path());
        Some(crate::workbench::view::roles::words([title, &*file]))
    }

    /// The name of the file that a document is the merged text of.
    pub(in crate::workbench) fn merge_name(&self, doc: &Document) -> Option<String> {
        Some(name(self.merge_for(doc)?.review.path()))
    }

    pub(in crate::workbench) fn active_merge(&self) -> Option<&MergeEditor> {
        self.merge_for(self.tabs.get(self.active)?.doc()?)
    }

    pub(super) fn open_merge(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        if self.git_update.is_some()
            || self.git_commit.running
            || !self.require_git(cx)
            || !self.git.changes.contains(&change)
            || !change.conflict
        {
            return;
        }
        let rename = self.git.rename_for(&change).cloned();
        if let Some(group) = rename.as_ref().filter(|g| g.both()) {
            return self.review_rename(group.clone(), w, cx);
        }
        // One name of a file that Git can't match with its other names. There
        // are no two sides to merge, so VS Code opens the file as well.
        match change.status.as_str() {
            "AU" | "UA" => return self.open_change(&change, w, cx),
            "DD" => {
                let text = format!(
                    "Both sides have deleted {} or given it another name. Stage it to confirm this.",
                    name(&change.path)
                );
                return self.message("info", text, cx);
            }
            _ => {}
        }
        if let Some(ix) = self.tabs.iter().position(|t| {
            t.doc()
                .and_then(|d| self.merge_for(d))
                .is_some_and(|m| m.review.path() == change.path)
        }) {
            self.activate(ix, w, cx);
            return;
        }
        let root = self.git_root().to_owned();
        let advanced = options::advanced(&self.settings);
        let load = cx.background_spawn(async move {
            let review = MergeReview::open_file(&change, &root, rename)?;
            let start = Start::git(&review, advanced)?;
            anyhow::Ok((review, start))
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let result = load.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if !app.require_git(cx) {
                    return;
                }
                let (review, start) = match result {
                    Ok(pair) => pair,
                    Err(e) => {
                        return app.message("warn", format!("Cannot open Merge Editor. {e}"), cx);
                    }
                };
                if app.git_root() != review.root()
                    || app.git_update.is_some()
                    || app.git_commit.running
                {
                    return;
                }
                app.show_merge(Review::Git(Box::new(review)), start, w, cx);
            });
        }));
    }

    pub(in crate::workbench) fn open_cli_merge(
        &mut self,
        paths: crate::cli::MergePaths,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let advanced = options::advanced(&self.settings);
        let target = paths.result.clone();
        // Independent of Git diff cancellation and provider startup.
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move { local::Local::open(paths, advanced) })
                .await;
            let _ = this.update_here(cx, |app, w, cx| match result {
                Ok((review, start)) => {
                    app.show_merge(Review::Local(Box::new(review)), start, w, cx)
                }
                Err(error) => {
                    app.wait_failed(&[&target]);
                    app.message("error", format!("Cannot open --merge. {error:#}"), cx);
                }
            });
        })
        .detach();
    }

    fn show_merge(&mut self, review: Review, start: Start, w: &mut Window, cx: &mut Context<Self>) {
        let local = matches!(review, Review::Local(_)).then(|| review.path().to_owned());
        if !self.merge_target_ready(&review, cx) {
            if let Some(result) = &local {
                self.wait_failed(&[result]);
            }
            return;
        }
        self.untitled += 1;
        let ix = self.add_doc(None, start.draft.clone(), w, cx);
        let doc = self.tabs[ix].doc_mut().unwrap();
        doc.title = kept::title(review.path());
        // Extensions don't see the result before it is saved.
        doc.address = None;
        let key = doc.editor.entity_id().as_u64();
        self.attach_merge(ix, review, start, w, cx);
        self.activate(ix, w, cx);
        if let Some(merge) = self.active_merge()
            && let Some(first) = merge.picked
        {
            merge.panes.start_at(first);
        }
        if let Some(result) = &local {
            self.merge_opened(key, result);
        }
    }

    /// Show the other texts beside a result that is there.
    fn attach_merge(
        &mut self,
        ix: usize,
        review: Review,
        start: Start,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.tabs[ix].editor().cloned() else {
            return;
        };
        let path = review.path().to_owned();
        let lang = document::language(&path).to_owned();
        let tabs = self.settings.tab_size(Some(&path), &lang);
        let Start {
            model,
            sides,
            titles,
            details,
            ..
        } = start;
        let pane = |text: &str, w: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut state = EditorState::new(w, cx)
                    .language(document::highlighter(&lang))
                    .indent_guides(false)
                    .auto_close(false)
                    .folding(false)
                    .tab_size(tabs)
                    .default_value(text.to_owned());
                state.set_readonly(true, cx);
                state
            })
        };
        let pane = |text: &str, w: &mut Window, cx: &mut Context<Self>| {
            let editor = pane(text, w, cx);
            bound::born(&editor, w, cx);
            editor
        };
        let left = pane(model.inputs[0].raw(), w, cx);
        let right = pane(model.inputs[1].raw(), w, cx);
        let base = pane(model.base.raw(), w, cx);
        for editor in [&left, &right, &base] {
            self.attach_layers(editor, cx);
        }
        let layout = Layout::load();
        let conflicts = || model.blocks.iter().enumerate();
        let first = (conflicts().find(|(ix, _)| !model.done(*ix)))
            .or_else(|| conflicts().find(|(_, block)| block.conflicting()))
            .map(|(ix, _)| ix);
        let panes = Panes::new(
            [left, right, editor.clone(), base],
            Rc::new(model),
            layout,
            w,
            cx,
        );
        self.git_merges.insert(
            editor.entity_id().as_u64(),
            MergeEditor {
                review: Arc::new(review),
                choice: None,
                sides,
                titles: Rc::new(titles),
                details,
                layout,
                panes,
                picked: first,
                compare: None,
                rebuild: None,
            },
        );
        self.set_mode(ix, lang, false, cx);
        // The settings may have changed while the texts were compared.
        self.refresh_merges(cx);
    }

    /// Open the conflict in front or the only one.
    fn open_selected_merge(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.active_merge().is_some_and(MergeEditor::is_local) {
            return;
        }
        let conflicts = self.git.changes.iter().filter(|c| c.conflict);
        let active = self
            .active_path()
            .or_else(|| self.active_merge().map(|m| m.review.path()));
        let selected = conflicts
            .clone()
            .find(|c| Some(c.path.as_path()) == active)
            .or_else(|| {
                let mut groups = conflicts.filter(|c| self.git.visible_change(c));
                let first = groups.next()?;
                groups.next().is_none().then_some(first)
            });
        if let Some(change) = selected.cloned() {
            self.open_merge(change, w, cx);
        } else {
            self.show_side(Sidebar::Git, w, cx);
            self.message("info", "Select a conflicted file in Source Control.", cx);
        }
    }

    fn choose_merge_file(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.git_update.is_some() || !self.merge_available(id) {
            return;
        }
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc) else {
            return;
        };
        let key = doc.editor.entity_id().as_u64();
        if id == DELETE && doc.dirty() {
            return self.message(
                "warn",
                "Undo or save the draft elsewhere before choosing deletion.",
                cx,
            );
        }
        let Some(merge) = self.git_merges.get_mut(&key) else {
            return;
        };
        let deleted = merge.review.git().and_then(MergeReview::deleted);
        merge.choice = match id {
            DELETE => deleted,
            KEEP if deleted == Some(Side::Current) => Some(Side::Incoming),
            KEEP | CURRENT_MODE => Some(Side::Current),
            _ => Some(Side::Incoming),
        };
        cx.notify();
    }

    /// All merges look the same, also those that are opened later.
    fn arrange_merges(&mut self, layout: Layout, cx: &mut Context<Self>) {
        for merge in self.git_merges.values_mut() {
            merge.layout = layout;
            merge.refresh(cx);
        }
        self.keep_merge_layout(layout, cx);
        cx.notify();
    }

    fn keep_merge_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if let Err(error) = layout.store() {
            self.message(
                "warn",
                format!("Could not keep the layout of the merge editor. {error:#}"),
                cx,
            );
        }
    }

    fn go_to_conflict(&mut self, next: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active).and_then(Tab::doc) else {
            return;
        };
        let key = tab.editor.entity_id().as_u64();
        let Some(merge) = self.git_merges.get_mut(&key) else {
            return;
        };
        let (panes, model) = (&merge.panes, merge.model());
        let pane = panes.last.get();
        let (places, line) = (&panes.sight.places[pane], panes.line.get());
        let mut open = (0..places.len()).filter(|&ix| !model.done(ix));
        let found = if next {
            let first = open.clone().next();
            open.find(|&ix| places[ix].start > line).or(first)
        } else {
            let last = open.clone().next_back();
            open.rfind(|&ix| places[ix].end < line).or(last)
        };
        let Some(ix) = found else {
            return self.message(
                "info",
                "All conflicts are handled. The merge can be completed now.",
                cx,
            );
        };
        let place = places[ix].clone();
        let editor = panes.editors[pane].clone();
        w.focus(&editor.focus_handle(cx), cx);
        editor.update(cx, |state, cx| {
            let text = state.text();
            let line = place.start.min(text.lines_len().saturating_sub(1));
            let start = text.line_start_offset(line);
            let blank = |ch: &char| matches!(ch, ' ' | '\t');
            let indent = text.slice_line(line).chars().take_while(blank).count();
            state.set_selected_range(start + indent..start + indent, cx);
        });
        panes::reveal(&editor, place, 0.2, cx);
        panes.keep_line(cx);
        merge.picked = Some(ix);
        cx.notify();
    }

    fn resolve_conflict(
        &mut self,
        ix: usize,
        state: State,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_merge(|model| model.set(&[(ix, state)]), w, cx);
        self.pick_conflict(ix, cx);
    }

    fn pick_conflict(&mut self, ix: usize, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        if let Some(key) = doc.map(|doc| doc.editor.entity_id().as_u64())
            && let Some(merge) = self.git_merges.get_mut(&key)
        {
            merge.picked = Some(ix);
            cx.notify();
        }
    }

    /// Another editor has the focus, or one has to scroll with the others.
    fn merge_drawn(
        &mut self,
        key: u64,
        focused: Option<usize>,
        wraps: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(merge) = self.git_merges.get_mut(&key) {
            if let Some(focused) = focused {
                merge.use_editor(focused, cx);
            }
            if wraps {
                merge.panes.rewrap(merge.layout, cx);
            }
        }
        cx.notify();
    }

    /// Change the result in one step that can be undone.
    fn edit_merge(
        &mut self,
        change: impl FnOnce(&mut Model),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ix = self.active;
        let Some(doc) = self.tabs.get(ix).and_then(Tab::doc) else {
            return;
        };
        let (editor, old) = (doc.editor.clone(), doc.text.clone());
        let key = editor.entity_id().as_u64();
        let state = editor.read(cx);
        if state.is_composing() || state.value() != old || !state.is_editable() {
            return;
        }
        let selections = state.selections();
        let Some(merge) = self.git_merges.get_mut(&key) else {
            return;
        };
        merge.panes.edit(change);
        let next = merge.model().result.raw().to_owned();
        if next != old.as_ref() {
            let edits = document::Tracked::between(&old, &next);
            let ranges = edits.follow(&selections);
            let keep = tracked::Keep::Offset;
            self.edit_text(&editor, &edits, &next, ranges, keep, w, cx);
            self.changed(ix, w, cx);
        }
        if let Some(merge) = self.git_merges.get_mut(&key) {
            merge.refresh(cx);
            merge.panes.keep_line(cx);
        }
        cx.notify();
    }

    /// The text of a result is different now, by typing or by a command.
    pub(in crate::workbench) fn merge_edited(
        &mut self,
        ix: usize,
        replayed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs.get(ix).and_then(Tab::doc) else {
            return;
        };
        let (key, text) = (doc.editor.entity_id().as_u64(), doc.text.clone());
        let Some(merge) = self.git_merges.get_mut(&key) else {
            return;
        };
        if merge.model().result.raw() != text.as_ref() {
            merge
                .panes
                .edit(|model| model.edited(text.to_string(), replayed));
        }
        if merge.deleting() {
            merge.choice = None;
        }
        merge.refresh(cx);
        merge.compare = Some(cx.spawn(async move |owner, cx| {
            let pause = Duration::from_millis(60);
            cx.background_executor().timer(pause).await;
            let texts = owner.update(cx, |app, _| {
                let model = app.git_merges.get(&key)?.model();
                Some((model.base.clone(), model.result.clone(), model.advanced))
            });
            let Ok(Some((base, result, advanced))) = texts else {
                return;
            };
            let compare = async move { (model::compare(&base, &result, advanced), result) };
            let (found, result) = cx.background_spawn(compare).await;
            let _ = owner.update(cx, |app, cx| {
                if let Some(merge) = app.git_merges.get_mut(&key)
                    && merge.model().result.raw() == result.raw()
                    && merge.model().advanced == advanced
                {
                    merge.panes.edit(|model| model.compared(found));
                    merge.refresh(cx);
                    cx.notify();
                }
            });
        }));
    }

    /// Something in a row above a place was clicked.
    fn run_merge_action(
        &mut self,
        key: u64,
        model: &std::rc::Weak<Model>,
        ix: usize,
        act: Act,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        if doc.is_none_or(|doc| doc.editor.entity_id().as_u64() != key) {
            return;
        }
        let Some(merge) = self.git_merges.get(&key) else {
            return;
        };
        // The row was for an earlier text.
        let same = |old: Rc<Model>| Rc::ptr_eq(&old, &merge.panes.sight.model);
        if !model.upgrade().is_some_and(same) {
            return;
        }
        match act {
            Act::Set(state) => self.resolve_conflict(ix, state, w, cx),
            Act::Ignore(side) => self.ignore_side(ix, side, cx),
        }
    }

    /// With an extension host this is like a document of an extension.
    fn open_merge_base(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(merge) = self.active_merge() else {
            return;
        };
        let path = merge.review.path();
        let Some(uri) = crate::address::with("code-gpui-merge-base:", path) else {
            return self.message("error", "Cannot open the base of this file path.", cx);
        };
        let text = merge.model().base.raw().to_owned();
        let title = format!("{} (Base)", name(path));
        let label = self.workspace.project.label(path);
        let language_id = document::language(path).to_owned();
        if self.host.is_some() {
            return self.send(
                json!({"type":"showText", "uri":uri, "text":text, "title":title,
                "resourceLabel":label, "languageId":language_id}),
            );
        }
        self.version += 1;
        let document = crate::host::VirtualDocument {
            draft: None,
            draft_history: None,
            crlf: None,
            debug_session: None,
            debug_context: None,
            writable: false,
            // Nobody waits for the answer, but only a request opens an editor.
            request_id: Some(0),
            label: crate::host::VirtualLabel {
                model: 0,
                uri,
                title,
                resource_label: Some(label),
                description: None,
            },
            language_id,
            text,
            version: self.version,
            anchor: None,
            active_position: None,
            placement: Default::default(),
        };
        self.virtual_document(document, w, cx);
    }

    fn open_merged_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(merge) = self.active_merge() else {
            return;
        };
        let path = merge.review.path().to_owned();
        // The editor says itself if a file of another computer is missing.
        if crate::remote::is(&path) || path.is_file() {
            self.open_text(&path, Default::default(), w, cx);
        } else {
            self.message("info", format!("{} does not exist yet.", name(&path)), cx);
        }
    }

    fn compare_with_base(&mut self, side: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(merge) = self.active_merge() else {
            return;
        };
        let path = merge.review.path();
        if crate::address::of(path).is_none() {
            return self.message("error", "Cannot compare this file path.", cx);
        }
        let uri = |scheme: &str| crate::address::with(scheme, path).unwrap_or_default();
        let title = &merge.titles[side];
        let model = merge.model();
        let texts = [&model.base, &model.inputs[side]].map(|text| text.raw().to_owned());
        let line = merge.panes.editors[side].read(cx).cursor_position().line;
        let labels = ("Base".to_owned(), title.clone());
        let name = format!("{} (Base ↔ {title})", name(path));
        let (original, modified) = (uri("code-gpui-merge-base:"), uri(merge.in_git(side)));
        let rules = self.diff_rules(path);
        let [base, input] = texts;
        let prepare = cx.background_spawn(async move { diff::Prepared::with(base, input, rules) });
        cx.spawn_in(w, async move |this, cx| {
            let prepared = prepare.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let mut editor = diff::DiffEditor::new(name, original, modified, prepared);
                editor.merge_labels = Some(labels);
                let ix = app.show_diff(editor, Default::default(), w, cx);
                if let Some(Tab::Diff(diff, _)) = app.tabs.get(ix) {
                    let line = line as usize;
                    let at = document::Pos { line, character: 0 };
                    diff.reveal(at, at, 2);
                }
            });
        })
        .detach();
    }
}
