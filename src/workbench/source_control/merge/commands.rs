//! The commands of the merge editor, with the names of VS Code where it has
//! them.
use super::*;
use gpui_kit::component::native_menu::NativeMenu;

pub(in crate::workbench) const OPEN: &str = "git.openMergeEditor";
pub(in crate::workbench) const ACCEPT: &str = "mergeEditor.acceptMerge";
pub(in crate::workbench) const ABORT: &str = "mergeEditor.abort";
pub(in crate::workbench) const KEEP: &str = "mergeEditor.keepFile";
pub(in crate::workbench) const DELETE: &str = "mergeEditor.acceptDeletion";
pub(in crate::workbench) const CURRENT_MODE: &str = "mergeEditor.useCurrentMode";
pub(in crate::workbench) const INCOMING_MODE: &str = "mergeEditor.useIncomingMode";
pub(in crate::workbench) const CURRENT: &str = "merge-conflict.accept.current";
pub(in crate::workbench) const INCOMING: &str = "merge-conflict.accept.incoming";
pub(in crate::workbench) const BOTH: &str = "merge-conflict.accept.both";
pub(in crate::workbench) const NEXT: &str = "merge-conflict.next";
pub(in crate::workbench) const PREVIOUS: &str = "merge-conflict.previous";
pub(in crate::workbench) const NEXT_OPEN: &str = "merge.goToNextUnhandledConflict";
pub(in crate::workbench) const PREVIOUS_OPEN: &str = "merge.goToPreviousUnhandledConflict";
pub(in crate::workbench) const TOGGLE_LEFT: &str = "merge.toggleActiveConflictInput1";
pub(in crate::workbench) const TOGGLE_RIGHT: &str = "merge.toggleActiveConflictInput2";
pub(in crate::workbench) const ALL_LEFT: &str = "merge.acceptAllInput1";
pub(in crate::workbench) const ALL_RIGHT: &str = "merge.acceptAllInput2";
pub(in crate::workbench) const ALL_COMBINED: &str = "mergeEditor.acceptAllCombination";
pub(in crate::workbench) const RESET: &str = "mergeEditor.resetResultToBaseAndAutoMerge";
pub(in crate::workbench) const COMPARE_LEFT: &str = "mergeEditor.compareInput1WithBase";
pub(in crate::workbench) const COMPARE_RIGHT: &str = "mergeEditor.compareInput2WithBase";
pub(in crate::workbench) const SWITCH: &str = "mergeEditor.toggleBetweenInputs";
pub(in crate::workbench) const MIXED: &str = "merge.mixedLayout";
pub(in crate::workbench) const COLUMNS: &str = "merge.columnLayout";
pub(in crate::workbench) const BASE: &str = "merge.showBase";
pub(in crate::workbench) const BASE_TOP: &str = "merge.showBaseTop";
pub(in crate::workbench) const BASE_CENTER: &str = "merge.showBaseCenter";
pub(in crate::workbench) const ALL_CHANGES: &str = "merge.showNonConflictingChanges";
pub(in crate::workbench) const OPEN_BASE: &str = "merge.openBaseEditor";
pub(in crate::workbench) const OPEN_RESULT: &str = "merge.openResult";
pub(in crate::workbench) const ASK_AGAIN: &str = "mergeEditor.resetCloseWithConflictsChoice";

/// The commands, and whether the palette has them.
const COMMANDS: &[(&str, bool)] = &[
    (OPEN, true),
    (ACCEPT, true),
    (ABORT, true),
    (KEEP, true),
    (DELETE, true),
    (CURRENT_MODE, true),
    (INCOMING_MODE, true),
    (CURRENT, true),
    (INCOMING, true),
    (BOTH, true),
    (NEXT, true),
    (PREVIOUS, true),
    (NEXT_OPEN, true),
    (PREVIOUS_OPEN, true),
    (TOGGLE_LEFT, true),
    (TOGGLE_RIGHT, true),
    (ALL_LEFT, true),
    (ALL_RIGHT, true),
    (ALL_COMBINED, true),
    (RESET, true),
    (COMPARE_LEFT, true),
    (COMPARE_RIGHT, true),
    (SWITCH, true),
    (MIXED, false),
    (COLUMNS, false),
    (BASE, false),
    (BASE_TOP, false),
    (BASE_CENTER, false),
    (ALL_CHANGES, false),
    (OPEN_BASE, true),
    (OPEN_RESULT, false),
    (ASK_AGAIN, true),
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    COMMANDS.iter().any(|(own, _)| *own == id)
}

/// Where the shortcuts of these commands work. They have to win over those
/// of a text editor.
pub(crate) fn key_context(id: &str) -> Option<&'static str> {
    matches!(id, ACCEPT | SWITCH).then_some("MergeEditor > Input")
}

impl MergeEditor {
    /// Whether the result is between both sides.
    pub(in crate::workbench) fn columns(&self) -> bool {
        self.layout.columns
    }
}

impl Workbench {
    /// Whether the palette has a command now.
    pub(in crate::workbench) fn merge_available(&self, id: &str) -> bool {
        let Some((_, listed)) = COMMANDS.iter().find(|(own, _)| *own == id) else {
            return true;
        };
        if id == OPEN {
            return !self.active_merge().is_some_and(MergeEditor::is_local)
                && self.git.changes.iter().any(|c| c.conflict);
        }
        if id == ASK_AGAIN {
            return true;
        }
        *listed
            && self.active_merge().is_some_and(|merge| match id {
                ACCEPT => merge.has_choice(),
                KEEP | DELETE => (merge.review.git()).is_some_and(|git| git.deleted().is_some()),
                CURRENT_MODE | INCOMING_MODE => (merge.review.git())
                    .is_some_and(|git| git.deleted().is_none() && git.needs_choice()),
                NEXT | PREVIOUS | NEXT_OPEN | PREVIOUS_OPEN => merge.model().open_count() > 0,
                CURRENT | INCOMING | BOTH => merge.active().is_some(),
                _ => true,
            })
    }

    /// The `when` names that tell about merges.
    pub(in crate::workbench) fn merge_context(
        &self,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let merge = self.active_merge();
        let layout = merge.map(|merge| merge.layout);
        let is = |test: fn(Layout) -> bool| layout.is_some_and(test);
        [
            ("isMergeEditor", merge.is_some()),
            ("isMergeResultEditor", merge.is_some()),
            ("mergeEditorShowBase", is(|layout| layout.show_base)),
            ("mergeEditorShowBaseAtTop", is(|layout| layout.base_at_top)),
            (
                "mergeEditorShowNonConflictingChanges",
                is(|layout| layout.show_non_conflicting_changes),
            ),
        ]
        .into_iter()
    }

    pub(in crate::workbench) fn merge_layout(&self) -> Option<&'static str> {
        let columns = self.active_merge()?.layout.columns;
        Some(if columns { "columns" } else { "mixed" })
    }

    /// The layouts of the merge in front, for a menu.
    pub(in crate::workbench) fn merge_menu(&self, menu: NativeMenu) -> NativeMenu {
        let Some(merge) = self.active_merge() else {
            return menu;
        };
        let layout = merge.layout;
        let item = |menu: NativeMenu, title: &'static str, on: bool, id: &'static str| {
            menu.menu_with_check(title, on, Box::new(Cmd(id)))
        };
        let menu = menu.menu("Open File", Box::new(Cmd(OPEN_RESULT)));
        let menu = item(menu.separator(), "Mixed Layout", !layout.columns, MIXED);
        let menu = item(menu, "Column Layout", layout.columns, COLUMNS).separator();
        let menu = if layout.columns {
            item(menu, "Show Base", layout.show_base, BASE)
        } else {
            let top = layout.show_base && layout.base_at_top;
            let menu = item(menu, "Show Base Top", top, BASE_TOP);
            item(menu, "Show Base Center", layout.center(), BASE_CENTER)
        };
        item(
            menu.separator(),
            "Show Non-Conflicting Changes",
            layout.show_non_conflicting_changes,
            ALL_CHANGES,
        )
    }

    pub(in crate::workbench) fn merge_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == OPEN {
            return self.open_selected_merge(w, cx);
        }
        if id == ASK_AGAIN {
            return self.close_with_conflicts(false, cx);
        }
        let Some(merge) = self.active_merge() else {
            // In other editors the built-in extension has these names.
            if id.starts_with("merge-conflict.") {
                self.send(json!({"type":"command","id":id,"args":[]}));
            }
            return;
        };
        match id {
            KEEP | DELETE | CURRENT_MODE | INCOMING_MODE => self.choose_merge_file(id, cx),
            ACCEPT | ABORT => self.finish_merge(id == ABORT, w, cx),
            MIXED | COLUMNS | BASE | BASE_TOP | BASE_CENTER | ALL_CHANGES => {
                let next = merge.layout.after(id);
                self.arrange_merges(next, cx);
            }
            NEXT | NEXT_OPEN => self.go_to_conflict(true, w, cx),
            PREVIOUS | PREVIOUS_OPEN => self.go_to_conflict(false, w, cx),
            SWITCH => {
                let left = &merge.panes.editors[0];
                let on_left = left.focus_handle(cx).is_focused(w);
                let editor = &merge.panes.editors[usize::from(on_left)];
                w.focus(&editor.focus_handle(cx), cx);
            }
            OPEN_BASE => self.open_merge_base(w, cx),
            OPEN_RESULT => self.open_merged_file(w, cx),
            COMPARE_LEFT => self.compare_with_base(0, w, cx),
            COMPARE_RIGHT => self.compare_with_base(1, w, cx),
            ALL_LEFT | ALL_RIGHT => {
                let side = usize::from(id == ALL_RIGHT);
                let accept = |model: &Model| {
                    let states = model.states.iter().enumerate();
                    states
                        .map(|(ix, state)| (ix, state.with(side, true, false)))
                        .collect::<Vec<_>>()
                };
                self.edit_merge(|model| model.set(&accept(model)), w, cx);
            }
            ALL_COMBINED => {
                self.edit_merge(|model| model.set(&model.combinations()), w, cx);
            }
            RESET => self.edit_merge(Model::reset, w, cx),
            TOGGLE_LEFT | TOGGLE_RIGHT | CURRENT | INCOMING | BOTH => {
                let Some(ix) = merge.active() else {
                    return self.message(
                        "error",
                        "There is currently no conflict focused that can be toggled.",
                        cx,
                    );
                };
                let state = merge.model().states[ix];
                let next = match id {
                    TOGGLE_LEFT => state.toggle(0),
                    TOGGLE_RIGHT => state.toggle(1),
                    CURRENT => State::One(merge.side(Side::Current)),
                    INCOMING => State::One(merge.side(Side::Incoming)),
                    _ => State::Both {
                        first: merge.side(Side::Current),
                        smart: merge.model().blocks[ix].can_combine(),
                    },
                };
                self.resolve_conflict(ix, next, w, cx);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_one_title_and_the_keys_of_an_editor_come_second() {
        for (id, _) in COMMANDS {
            let mut own = crate::workbench::COMMANDS.iter().filter(|c| c.0 == *id);
            let (_, title, keys) = own.next().unwrap_or_else(|| panic!("{id}"));
            assert!(own.next().is_none(), "{id}");
            assert!(title.contains(": "), "{title}");
            assert_eq!(keys.is_empty(), key_context(id).is_none(), "{id}");
        }
    }
}
