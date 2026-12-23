//! A local file has one Document and one GPUI undo history. Inactive splits
//! display their own editor state. On activation the writable entity follows
//! focus, while the tab id, selections, decorations and scroll stay in the pane.
use super::*;
use editor_layout::Direction;
use std::ops::Range;

pub(super) struct View {
    pub view_id: u64,
    pub owner: Entity<EditorState>,
    pub occurrences: Option<gpui_kit::component::input::TextDecorationCollection>,
    pub editor: Entity<EditorState>,
    pub title: String,
    pub path: Option<PathBuf>,
    pub version: u64,
    pub dirty: bool,
    pub selection: (Pos, Pos),
    pub secondary: Vec<(Pos, Pos)>,
    pub language: String,
    indent: document::indentation::Indent,
    text: SharedString,
    _selection: gpui::Subscription,
}

pub(super) struct Position {
    ranges: Vec<(Range<usize>, bool)>,
    offset: gpui::Point<gpui::Pixels>,
    y: f64,
}

impl Position {
    pub(super) fn capture(editor: &EditorState) -> Self {
        Self {
            ranges: editor.selections(),
            offset: editor.scroll_offset(),
            y: editor.scroll_y_f64(),
        }
    }

    pub(super) fn rebase(&mut self, old: &Range<usize>, new: &Range<usize>) {
        for (range, _) in &mut self.ranges {
            *range = rebase(range.start, old, new)..rebase(range.end, old, new);
        }
    }

    pub(super) fn restore(self, state: &mut EditorState, cx: &mut Context<EditorState>) {
        state.set_selections(self.ranges, cx);
        state.set_scroll_offset(self.offset, cx);
        state.set_scroll_y_f64(self.y, cx);
    }
}

// GPUI uses byte offsets. Even where changed scalars share a UTF-8 prefix
// or suffix, never place the splice or a restored caret inside a scalar.
pub(super) fn splice(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    let prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let start = old.floor_char_boundary(prefix);
    let suffix = old[start..]
        .bytes()
        .rev()
        .zip(new[start..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let end = old.ceil_char_boundary(old.len() - suffix);
    (start..end, start..new.len() - (old.len() - end))
}

fn rebase(offset: usize, old: &Range<usize>, new: &Range<usize>) -> usize {
    if offset < old.start {
        offset
    } else if offset >= old.end {
        new.end + (offset - old.end)
    } else if offset == old.start {
        new.start
    } else {
        new.end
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

impl Workbench {
    pub(super) fn split_editor(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let focused = self.groups.focused();
        let source = self
            .groups
            .selected(focused)
            .filter(|&ix| !self.detached_tab(ix) && self.model_index(ix).is_some());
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
            let ix = self.add_linked_view(source, w, cx);
            self.activate(ix, w, cx);
        } else {
            self.focus_group_at(self.groups.focused(), w, cx);
        }
        self.sync_tabs();
    }

    pub(super) fn model_index(&self, ix: usize) -> Option<usize> {
        match self.tabs.get(ix)? {
            Tab::Linked(view) => self.editor_index(&view.owner),
            tab => tab.doc().map(|_| ix),
        }
    }

    pub(super) fn sibling_view(&self, ix: usize) -> Option<usize> {
        let model = self.model_index(ix)?;
        if model != ix {
            return Some(model);
        }
        let owner = &self.tabs[model].doc()?.editor;
        self.tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Linked(view) if &view.owner == owner))
    }

    pub(super) fn add_linked_view(
        &mut self,
        source: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let owner_ix = self.model_index(source).unwrap();
        let doc = self.tabs[owner_ix].doc().unwrap();
        // Duplicating a group can copy a background view. Use its own
        // cursor and scroll, even when the writable editor is elsewhere.
        let position = Position::capture(self.tabs[source].editor().unwrap().read(cx));
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language(document::highlighter(doc.language()))
                .indent_guides(false)
                .soft_wrap(self.wrap)
                .tab_size(doc.indent.editor())
                .default_value(doc.text.clone());
            state.set_readonly(true, cx);
            position.restore(&mut state, cx);
            state
        });
        let (selection, secondary) = document::selections(editor.read(cx));
        let subscription = cx.observe_in(&editor, w, |app, editor, _, cx| {
            let Some(Tab::Linked(view)) = app
                .tabs
                .iter_mut()
                .find(|tab| matches!(tab, Tab::Linked(v) if v.editor == editor))
            else {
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
                && view.path.is_some()
            {
                host.send(json!({
                    "type":"selection", "tabId":format!("text:{}", view.view_id),
                    "path":view.path, "version":view.version, "anchor":first.0,
                    "activePosition":first.1, "secondary":view.secondary,
                    "selectionSource":app.selection_input.source(&editor)
                }));
            }
        });
        let ix = self.tabs.len();
        self.tabs.push(Tab::Linked(Box::new(View {
            view_id: editor.entity_id().as_u64(),
            owner: doc.editor.clone(),
            occurrences: None,
            editor,
            title: doc.title.clone(),
            path: doc.path.clone(),
            version: doc.version,
            text: doc.text.clone(),
            dirty: doc.dirty(),
            selection,
            secondary,
            language: doc.language().to_owned(),
            indent: doc.indent,
            _selection: subscription,
        })));
        self.sync_diagnostics(cx);
        ix
    }

    pub(super) fn sync_linked(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            if !matches!(self.tabs[ix], Tab::Linked(_)) {
                continue;
            }
            let owner = self
                .model_index(ix)
                .expect("linked editor lost its document");
            let [Tab::Doc(doc), Tab::Linked(view)] =
                self.tabs.get_disjoint_mut([owner, ix]).unwrap()
            else {
                unreachable!()
            };
            view.version = doc.version;
            view.dirty = doc.dirty();
            if view.dirty {
                self.groups.keep(ix);
            }
            if view.path != doc.path {
                view.path.clone_from(&doc.path);
            }
            if view.title != doc.title {
                view.title.clone_from(&doc.title);
            }
            if view.language != doc.language() || view.indent != doc.indent {
                view.editor.update(cx, |state, cx| {
                    if view.language != doc.language() {
                        state.set_highlighter(document::highlighter(doc.language()).to_owned(), cx);
                    }
                    state.set_tab_size(doc.indent.editor(), cx);
                });
                view.language = doc.language().to_owned();
                view.indent = doc.indent;
            }
            if view.text == doc.text {
                continue;
            }
            let (old, new) = splice(&view.text, &doc.text);
            view.editor.update(cx, |state, cx| {
                let mut pos = Position::capture(state);
                pos.rebase(&old, &new);
                // Apply just the changed span so GPUI can track decorations.
                state.set_selected_range(old, cx);
                state.replace(doc.text[new].to_owned(), w, cx);
                pos.restore(state, cx);
            });
            view.text = doc.text.clone();
            self.decorations.edited_view(&view.editor, cx);
        }
    }

    pub(super) fn promote_linked(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.tabs.get(ix), Some(Tab::Linked(_))) {
            return;
        }
        self.sync_linked(w, cx);
        let owner = self.model_index(ix).unwrap();
        let [Tab::Doc(doc), Tab::Linked(view)] = self.tabs.get_disjoint_mut([owner, ix]).unwrap()
        else {
            unreachable!()
        };
        let old = Position::capture(doc.editor.read(cx));
        let next = Position::capture(view.editor.read(cx));
        doc.editor.update(cx, |state, cx| next.restore(state, cx));
        view.editor.update(cx, |state, cx| old.restore(state, cx));
        self.decorations
            .exchange_views(&doc.editor, &view.editor, &self.themes, cx);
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
        if !self.tabs.iter().any(|tab| matches!(tab, Tab::Linked(_))) {
            return active;
        }
        let mut discard = Vec::new();
        for group in 0..self.groups.len() {
            let mut kept = BTreeMap::new();
            let selected = self.groups.selected(group);
            for &ix in self.groups.indices(group) {
                // A placeholder represents a view in another window. Keep its
                // slot when groups join, even during an IME composition. The
                // ordinary deduplication runs on return to the main window.
                if self.detaching_tab(ix) {
                    continue;
                }
                let Some(model) = self.model_index(ix) else {
                    continue;
                };
                let prev = kept.entry(model).or_insert(ix);
                if *prev == ix {
                    continue;
                }
                let prefer = |slot| (slot == active, Some(slot) == selected, slot == model);
                let dropped = if prefer(ix) > prefer(*prev) {
                    std::mem::replace(prev, ix)
                } else {
                    ix
                };
                discard.push(dropped);
            }
            for (&model, &keep) in &kept {
                if keep != model
                    && !self.detaching_tab(model)
                    && self.groups.group_of(model) == Some(group)
                {
                    self.promote_linked(keep, w, cx);
                }
            }
        }
        discard.sort_unstable();
        for ix in discard.into_iter().rev() {
            debug_assert!(matches!(self.tabs[ix], Tab::Linked(_)));
            self.tabs.remove(ix);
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
        let (old, new) = splice("red 🐱 foo", "red 🐶🐱 foo");
        pos.rebase(&old, &new);
        assert_eq!(pos.ranges, [(8..12, true), (13..16, false), (0..3, false)]);
        let (old, new) = splice("red 🐶🐱 foo", "red 🐶 foo");
        pos.rebase(&old, &new);
        assert_eq!(pos.ranges, [(8..8, true), (9..12, false), (0..3, false)]);
        assert_eq!(pos.offset, offset);
        assert_eq!(pos.y, -17.5);
    }

    #[test]
    fn positions_track_insertions_replacements_and_unicode_boundaries() {
        let (old, new) = splice("a😀z", "a😃bc😀z");
        assert_eq!((old.clone(), new.clone()), (1..1, 1..7));
        assert_eq!(rebase(1, &old, &new), 7);
        assert_eq!(rebase(5, &old, &new), 11);
        let (old, new) = splice("a😀z", "a😃z");
        assert_eq!((old, new), (1..5, 1..5));
        assert_eq!(splice("a😀z", "a🠀z"), (1..5, 1..5));
        let (old, new) = splice("foo bar", "fbar");
        assert_eq!(rebase(3, &old, &new), 1);
        assert_eq!(rebase(7, &old, &new), 4);
    }
}
