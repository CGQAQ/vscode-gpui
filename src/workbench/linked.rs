//! A local file has one Document and one GPUI undo history. Inactive splits
//! display their own editor state. On activation the writable entity follows
//! focus, while the tab id, selections, decorations and scroll stay in the pane.
use super::*;
use editor_layout::Direction;
use gpui::{App, EntityId};
use std::ops::Range;

pub(super) struct View {
    pub view_id: u64,
    pub owner: Entity<EditorState>,
    pub occurrences: Option<gpui_kit::component::input::TextDecorationCollection>,
    pub debug_lines: gpui_kit::component::input::LineDecorationCollection,
    pub editor: Entity<EditorState>,
    pub title: String,
    pub path: Option<PathBuf>,
    /// How requests name the text, also if it is not a file.
    pub key: Option<PathBuf>,
    pub version: u64,
    pub dirty: bool,
    pub selection: (Pos, Pos),
    pub secondary: Vec<(Pos, Pos)>,
    pub language: String,
    indent: document::indentation::Indent,
    text: SharedString,
    /// Where it starts. The editor only knows this once it is drawn.
    start: Position,
    _selection: gpui::Subscription,
}

#[derive(Clone, PartialEq)]
pub(super) struct Position {
    ranges: Vec<(Range<usize>, bool)>,
    offset: gpui::Point<gpui::Pixels>,
    y: f64,
}

impl View {
    /// The place that its new editor gets before anyone sees it.
    pub(super) fn begin(&mut self, left: f32, top: f64, cx: &gpui::App) {
        let editor = self.editor.read(cx);
        self.start = Position {
            ranges: editor.selections(),
            offset: gpui::point(gpui::px(left), gpui::px(0.)),
            y: top,
        };
        (self.selection, self.secondary) = document::selections(editor);
    }
}

impl Position {
    pub(super) fn capture(editor: &EditorState) -> Self {
        Self {
            ranges: editor.selections(),
            offset: editor.scroll_offset(),
            y: editor.scroll_y_f64(),
        }
    }

    /// Whether the editor still has the same selections.
    pub(super) fn selects(&self, editor: &EditorState) -> bool {
        self.ranges == editor.selections()
    }

    /// The same view with other selections.
    pub(super) fn with(self, ranges: Vec<(Range<usize>, bool)>) -> Self {
        Self { ranges, ..self }
    }

    pub(super) fn follow(&mut self, edits: &document::Tracked) {
        self.ranges = edits.follow(&self.ranges);
    }

    pub(super) fn restore(self, state: &mut EditorState, cx: &mut Context<EditorState>) {
        state.set_selections(self.ranges, cx);
        state.set_scroll_offset(self.offset, cx);
        state.set_scroll_y_f64(self.y, cx);
    }
}

/// What changed in a text, and where the selections are afterwards.
type Change = (
    Entity<EditorState>,
    document::Tracked,
    Vec<(Range<usize>, bool)>,
);

impl View {
    pub(super) fn position(&self, cx: &App) -> Position {
        let editor = self.editor.read(cx);
        let now = Position::capture(editor);
        match editor.visible_row_range() {
            Some(_) => now,
            None => self.start.clone().with(now.ranges),
        }
    }

    /// Take over what the document knows. The text of the editor changes
    /// afterwards, with what this returns.
    pub(super) fn follow(&mut self, doc: &Document, cx: &mut App) -> Option<Change> {
        self.version = doc.version;
        self.dirty = doc.dirty();
        if self.path != doc.path {
            self.path.clone_from(&doc.path);
        }
        if self.key.as_deref() != doc.key() {
            self.key = doc.key().map(Path::to_owned);
        }
        if self.title != doc.title {
            self.title.clone_from(&doc.title);
        }
        if self.language != doc.language() || self.indent != doc.indent {
            self.editor.update(cx, |state, cx| {
                if self.language != doc.language() {
                    state.set_highlighter(doc.highlighter().to_owned(), cx);
                }
                state.set_tab_size(doc.indent.editor(), cx);
            });
            self.language = doc.language().to_owned();
            self.indent = doc.indent;
        }
        if self.text == doc.text {
            return None;
        }
        let edits = doc.latest_edits(&self.text);
        let ranges = edits.follow(&self.editor.read(cx).selections());
        self.text = doc.text.clone();
        Some((self.editor.clone(), edits, ranges))
    }
}

pub(super) fn is_split(id: &str) -> bool {
    matches!(
        id,
        "split"
            | "split.down"
            | "workbench.action.splitEditor"
            | "workbench.action.splitEditorLeft"
            | "workbench.action.splitEditorRight"
            | "workbench.action.splitEditorUp"
            | "workbench.action.splitEditorDown"
            | "workbench.action.splitEditorOrthogonal"
    )
}

/// Show what is folded in each of two editors of a text in the other one.
pub(super) fn exchange_folds(a: &Entity<EditorState>, b: &Entity<EditorState>, cx: &mut App) {
    let [x, y] = [a, b].map(|editor| tracked::Folds::capture(editor.read(cx)));
    if x == y {
        return;
    }
    for (editor, folds) in [(a, y), (b, x)] {
        editor.update(cx, |state, cx| {
            state.unfold_all(cx);
            folds.restore(state, &document::Tracked::default(), None, cx);
        });
    }
}

impl Workbench {
    /// The editor whose text this one only shows, in another group, in the
    /// other half of a tab or in another window.
    pub(super) fn source_behind(&self, editor: EntityId) -> Option<EntityId> {
        let mut views = self.linked_views();
        let view = views.find(|view| view.editor.entity_id() == editor);
        view.map(|view| view.owner.entity_id())
            .or_else(|| self.source_of_twin(editor))
            .or_else(|| self.detached.source_behind(editor))
    }

    /// The views on the screen that only show the text of a document.
    pub(super) fn shown_views(&self) -> impl Iterator<Item = (&Document, &View)> {
        let tabs = (0..self.groups.len()).filter_map(|group| self.groups.showing(group));
        let views = tabs.flat_map(|ix| {
            let own = match self.tabs.get(ix) {
                Some(Tab::Linked(view)) => Some(view.as_ref()),
                _ => None,
            };
            own.into_iter().chain(self.mirrored(ix))
        });
        views.filter_map(|view| Some((self.text_in(view.owner.entity_id())?, view)))
    }

    pub(super) fn split_editor(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let focused = self.groups.focused();
        let source = self
            .groups
            .selected(focused)
            .filter(|&ix| !self.detached_tab(ix) && self.can_duplicate(ix));
        let down = self
            .settings
            .get("workbench.editor.openSideBySideDirection", "")
            == "down";
        let dir = match id {
            "workbench.action.splitEditorLeft" => Direction::Left,
            "workbench.action.splitEditorRight" => Direction::Right,
            "workbench.action.splitEditorUp" => Direction::Up,
            "split.down" | "workbench.action.splitEditorDown" => Direction::Down,
            _ if down != (id == "workbench.action.splitEditorOrthogonal") => Direction::Down,
            _ => Direction::Right,
        };
        if !self.groups.add_empty(focused, dir) {
            return;
        }
        if let Some(source) = source {
            self.keep_preview(source, cx);
            let ix = self.add_copy(source, w, cx);
            self.activate(ix, w, cx);
        } else {
            self.focus_group_at(self.groups.focused(), w, cx);
        }
        self.sync_tabs();
    }

    pub(super) fn model_index(&self, ix: usize) -> Option<usize> {
        let tab = self.tabs.get(ix)?;
        match tab.followed() {
            Some(owner) => self.editor_index(owner),
            None => tab.doc().map(|_| ix),
        }
    }

    pub(super) fn sibling_view(&self, ix: usize) -> Option<usize> {
        if self.tabs.get(ix)?.book().is_some() {
            return self.other_book(ix);
        }
        let model = self.model_index(ix)?;
        if model != ix {
            return Some(model);
        }
        let owner = &self.tabs[model].doc()?.editor;
        self.tabs
            .iter()
            .position(|tab| tab.followed() == Some(owner))
    }

    pub(super) fn add_linked_view(
        &mut self,
        source: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let ix = self.tabs.len();
        let view = self.linked_view(source, w, cx);
        self.tabs.push(Tab::Linked(Box::new(view)));
        self.sync_diagnostics(cx);
        self.sync_test_rulers(cx);
        ix
    }

    /// Every view that only shows the text of a document.
    pub(super) fn linked_views(&self) -> impl Iterator<Item = &View> {
        let tabs = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Linked(view) => Some(view.as_ref()),
            _ => None,
        });
        tabs.chain((self.halves.iter()).filter_map(|half| match &half.other {
            halves::Other::View(view) => Some(view.as_ref()),
            halves::Other::Defaults(_) => None,
        }))
    }

    /// Another view of the text in a tab, at the same place.
    pub(super) fn linked_view(
        &self,
        source: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> View {
        let owner_ix = self.model_index(source).unwrap();
        let doc = self.tabs[owner_ix].doc().unwrap();
        // Duplicating a group can copy a background view. Use its own
        // cursor and scroll, even when the writable editor is elsewhere.
        let shown = self.tabs[source].editor().unwrap_or(&doc.editor);
        let position = Position::capture(shown.read(cx));
        let path = doc.path.as_deref();
        let icons = self.settings.has_icon_column(path, doc.language());
        let points = self.debug.markers(path, icons, cx);
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language(doc.highlighter())
                .indent_guides(false)
                .auto_close(false)
                .searchable(false)
                .tab_size(doc.indent.editor())
                .default_value(doc.text.clone());
            state.set_readonly(true, cx);
            position.clone().restore(&mut state, cx);
            state
        });
        self.attach_layers(&editor, cx);
        // Its text stays in place when it gets the keyboard.
        let debug_lines = editor.update(cx, |state, cx| {
            state.create_line_decorations_collection(points, cx)
        });
        let (selection, secondary) = document::selections(editor.read(cx));
        let subscription = cx.observe_here(&editor, w, |app, editor, _, cx| {
            let Some(Tab::Linked(view)) = app
                .tabs
                .iter_mut()
                .find(|tab| matches!(tab, Tab::Linked(v) if v.editor == editor))
            else {
                app.half_moved(&editor, cx);
                return;
            };
            let (first, others) = document::selections(editor.read(cx));
            if view.selection == first && view.secondary == others {
                return;
            }
            view.selection = first;
            view.secondary = others;
            app.cursor_goals.remove(&format!("text:{}", view.view_id));
            if let Some(host) = &app.host
                && view.key.is_some()
            {
                host.send(json!({
                    "type":"selection", "tabId":format!("text:{}", view.view_id),
                    "path":view.key, "version":view.version, "anchor":first.0,
                    "activePosition":first.1, "secondary":view.secondary,
                    "selectionSource":app.selection_input.source(&editor)
                }));
            }
        });
        View {
            view_id: editor.entity_id().as_u64(),
            owner: doc.editor.clone(),
            occurrences: None,
            debug_lines,
            editor,
            title: doc.title.clone(),
            path: doc.path.clone(),
            key: doc.key().map(Path::to_owned),
            version: doc.version,
            text: doc.text.clone(),
            start: position,
            dirty: doc.dirty(),
            selection,
            secondary,
            language: doc.language().to_owned(),
            indent: doc.indent,
            _selection: subscription,
        }
    }

    pub(super) fn sync_linked(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            if self.tabs[ix].followed().is_none() {
                continue;
            }
            let owner = self
                .model_index(ix)
                .expect("linked editor lost its document");
            let [owner, tab] = self.tabs.get_disjoint_mut([owner, ix]).unwrap();
            let doc = owner.doc().expect("linked editor lost its document");
            if doc.dirty() {
                self.groups.keep(ix);
            }
            let changed = match tab {
                Tab::Linked(view) => view.follow(doc, cx),
                Tab::Custom(page) => {
                    page.follow(doc);
                    None
                }
                _ => None,
            };
            if let Some((editor, edits, ranges)) = changed {
                let (text, version) = (doc.text.clone(), doc.version);
                self.colors_edited(editor.entity_id(), &edits);
                self.folds_edited(editor.entity_id(), &edits);
                self.edit_text(&editor, &edits, &text, ranges, tracked::Keep::Top, w, cx);
                self.decorations.follow(&editor, &edits, version, cx);
            }
        }
        self.sync_twins(w, cx);
        self.sync_halves(w, cx);
    }

    pub(super) fn promote_linked(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.tabs.get(ix), Some(Tab::Twin(_))) {
            return self.promote_twin(ix, w, cx);
        }
        if self.tabs.get(ix).and_then(Tab::followed).is_none() {
            return;
        }
        self.sync_linked(w, cx);
        let owner = self.model_index(ix).unwrap();
        let [Tab::Doc(doc), Tab::Linked(view)] = self.tabs.get_disjoint_mut([owner, ix]).unwrap()
        else {
            return self.pass_text(owner, ix, w, cx);
        };
        let old = Position::capture(doc.editor.read(cx));
        let next = view.position(cx);
        view.start = old.clone();
        self.folding.exchange(&doc.editor, &view.editor);
        exchange_folds(&doc.editor, &view.editor, cx);
        doc.editor.update(cx, |state, cx| next.restore(state, cx));
        view.editor.update(cx, |state, cx| old.restore(state, cx));
        self.decorations
            .exchange_views(&doc.editor, &view.editor, cx);
        std::mem::swap(&mut doc.view_id, &mut view.view_id);
        doc.snippet = None;
        doc.capture_selections(cx);
        (view.selection, view.secondary) = document::selections(view.editor.read(cx));
        self.tabs.swap(owner, ix);
    }

    // Moving tabs and joining groups can place siblings side by side in a
    // single tab strip. Keep the selected view and drop only redundant views.
    pub(super) fn coalesce_views(
        &mut self,
        mut active: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let shared = |tab: &Tab| matches!(tab, Tab::Linked(_) | Tab::Custom(_) | Tab::Twin(_));
        if !self.tabs.iter().any(shared) {
            return active;
        }
        let mut discard = Vec::new();
        for group in 0..self.groups.len() {
            let mut kept: Vec<(usize, usize)> = Vec::new();
            let selected = self.groups.selected(group);
            for &ix in self.groups.indices(group) {
                // A placeholder represents a view in another window. Keep its
                // slot when groups join, even during an IME composition. The
                // ordinary deduplication runs on return to the main window.
                if self.detaching_tab(ix) {
                    continue;
                }
                let Some(model) = self.own_index(ix) else {
                    continue;
                };
                let same = |(_, other): &&mut (usize, usize)| self.looks_same(ix, *other);
                let Some((_, prev)) = kept.iter_mut().find(same) else {
                    kept.push((model, ix));
                    continue;
                };
                let prefer = |slot| (slot == active, Some(slot) == selected, slot == model);
                let dropped = if prefer(ix) > prefer(*prev) {
                    std::mem::replace(prev, ix)
                } else {
                    ix
                };
                discard.push(dropped);
            }
            for (model, keep) in kept {
                if keep != model
                    && !self.detaching_tab(model)
                    && !self.groups.is_inner(model)
                    && self.groups.group_of(model) == Some(group)
                    && self.looks_same(model, keep)
                {
                    self.promote_linked(keep, w, cx);
                }
            }
        }
        discard.sort_unstable();
        for ix in discard.into_iter().rev() {
            let tab = self.tabs.remove(ix);
            debug_assert!(tab.doc().is_none());
            if let Some(pane) = tab.pane() {
                self.send(json!({"type":"dispose","id":pane.id}));
            }
            self.tell_gone(&tab);
            self.groups.removed(ix);
            if active != NO_EDITOR && active > ix {
                active -= 1;
            }
        }
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_positions_keep_direction_scroll_and_secondary_ranges_across_unicode_edits() {
        let mut pos = Position {
            ranges: vec![(4..8, true), (9..12, false), (0..3, false)],
            offset: gpui::point(gpui::px(-2.), gpui::px(-17.)),
            y: -17.5,
        };
        let offset = pos.offset;
        let (old, new) = ("red 🐱 foo", "red 🐶🐱 foo");
        pos.follow(&document::Tracked::between(old, new));
        // The new animal belongs to the selection that starts there.
        assert_eq!(pos.ranges, [(4..12, true), (13..16, false), (0..3, false)]);
        pos.follow(&document::Tracked::between(new, old));
        assert_eq!(pos.ranges, [(4..8, true), (9..12, false), (0..3, false)]);
        assert_eq!(pos.offset, offset);
        assert_eq!(pos.y, -17.5);
    }
}
