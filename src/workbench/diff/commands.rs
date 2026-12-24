//! The commands of comparisons. Most of them change a setting, as in VS Code,
//! so all comparisons follow.
use super::*;
use crate::{
    document,
    workbench::{Cmd, Tab, notebook, signals::Signal},
};
use gpui::Window;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(in crate::workbench) const NEXT: &str = "workbench.action.compareEditor.nextChange";
pub(in crate::workbench) const PREVIOUS: &str = "workbench.action.compareEditor.previousChange";
pub(in crate::workbench) const TOGGLE_INLINE: &str = "toggle.diff.renderSideBySide";
pub(in crate::workbench) const INLINE: &str = "diffEditor.setViewMode.inline";
pub(in crate::workbench) const SIDE_BY_SIDE: &str = "diffEditor.setViewMode.sideBySide";
pub(in crate::workbench) const AUTOMATIC: &str = "diffEditor.setViewMode.automatic";
pub(in crate::workbench) const SPACE: &str = "diffEditor.toggleUseInlineViewWhenSpaceIsLimited";
pub(in crate::workbench) const WHITESPACE: &str = "toggle.diff.ignoreTrimWhitespace";
pub(in crate::workbench) const COLLAPSE: &str = "diffEditor.toggleCollapseUnchangedRegions";
pub(in crate::workbench) const COLLAPSE_ALL: &str = "diffEditor.collapseAllUnchangedRegions";
pub(in crate::workbench) const SHOW_ALL: &str = "diffEditor.showAllUnchangedRegions";
pub(in crate::workbench) const MOVES: &str = "diffEditor.toggleShowMovedCodeBlocks";
pub(in crate::workbench) const SYNC: &str = "multiDiffEditor.toggleSyncSplitView";
pub(in crate::workbench) const LEAVE_MOVE: &str = "diffEditor.exitCompareMove";
pub(in crate::workbench) const REVERT: &str = "diffEditor.revert";
pub(in crate::workbench) const SWITCH: &str = "diffEditor.switchSide";
pub(in crate::workbench) const PRIMARY: &str = "workbench.action.compareEditor.focusPrimarySide";
pub(in crate::workbench) const SECONDARY: &str =
    "workbench.action.compareEditor.focusSecondarySide";
pub(in crate::workbench) const OTHER: &str = "workbench.action.compareEditor.focusOtherSide";
pub(in crate::workbench) const OPEN_SIDE: &str = "workbench.action.compareEditor.openSide";
pub(in crate::workbench) const SWAP: &str = "workbench.action.compareEditor.swapSides";
/// The link after a comparison that ran out of time. Not a command by itself.
pub(super) const NO_LIMIT: &str = "diffEditor.maxComputationTime";

/// Commands with the titles of the palette, and those it leaves out.
const ALL: &[(&str, bool)] = &[
    (NEXT, true),
    (PREVIOUS, true),
    (TOGGLE_INLINE, true),
    (COLLAPSE_ALL, true),
    (SHOW_ALL, true),
    (REVERT, true),
    (SWITCH, true),
    (OPEN_SIDE, true),
    (SWAP, true),
    (INLINE, false),
    (SIDE_BY_SIDE, false),
    (AUTOMATIC, false),
    (SPACE, false),
    (WHITESPACE, false),
    (COLLAPSE, false),
    (MOVES, false),
    (SYNC, false),
    (LEAVE_MOVE, false),
    (PRIMARY, false),
    (SECONDARY, false),
    (OTHER, false),
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    ALL.iter().any(|(own, _)| *own == id)
}

/// The key context in which the shortcuts of these commands work.
pub(crate) fn key_context(id: &str) -> Option<&'static str> {
    if notebook::compare::handles(id) {
        return Some("NotebookComparison");
    }
    if viewer::handles(id) {
        return Some("DiffEditor");
    }
    handles(id).then_some("Comparison")
}

pub(in crate::workbench) fn file_uri(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    (url.scheme() == "file" && url.query().is_none() && url.fragment().is_none())
        .then(|| url.to_file_path().ok())?
}

/// The file that a side stands for, also when its text is from elsewhere.
pub(in crate::workbench) fn place(uri: &str) -> Option<PathBuf> {
    let (_, rest) = uri.split_once(':')?;
    let mut url = url::Url::parse(&format!("file:{rest}")).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    url.to_file_path().ok()
}

impl DiffEditor {
    pub(super) fn can_swap(&self) -> bool {
        self.writable() && self.git.is_none() && file_uri(&self.original).is_some()
    }

    /// The same texts with the sides exchanged.
    fn swapped(&self) -> Self {
        let state = &self.state;
        let rules = state.options.get().rules;
        let model = Model::with(state.new.clone(), state.old.clone(), rules);
        let title = match self.title.split_once(" ↔ ") {
            Some((left, right)) => format!("{right} ↔ {left}"),
            None => self.title.clone(),
        };
        let (original, modified) = (self.modified.clone(), self.original.clone());
        Self::new(title, original, modified, Prepared(model))
    }
}

impl Workbench {
    pub(in crate::workbench) fn comparison(&self, version: u64) -> Option<&DiffEditor> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.version == version => Some(&**diff),
            Tab::Changes(page) => page.list.comparison(version),
            _ => None,
        })
    }

    pub(in crate::workbench) fn active_comparison(&self) -> Option<&DiffEditor> {
        match self.front_tab()? {
            Tab::Diff(diff, _) => Some(diff),
            _ => None,
        }
    }

    /// The comparison for commands that do not need the focus.
    pub(in crate::workbench) fn visible_comparison(&self) -> Option<&DiffEditor> {
        self.active_comparison().or_else(|| {
            (0..self.groups.len())
                .filter(|&group| !self.groups.hides(group))
                .filter_map(|group| self.tabs.get(self.groups.selected(group)?))
                .find_map(|tab| match tab {
                    Tab::Diff(diff, _) => Some(&**diff),
                    _ => None,
                })
        })
    }

    /// Exchange a comparison in its tab. It gets a new version, because a
    /// version always means the same text to extensions.
    pub(in crate::workbench) fn replace_comparison(&mut self, version: u64, mut next: DiffEditor) {
        self.version += 1;
        next.version = self.version;
        for tab in &mut self.tabs {
            let shown = match tab {
                Tab::Diff(diff, _) if diff.version == version => Some(&mut **diff),
                Tab::Changes(page) => page.list.comparison_mut(version),
                _ => None,
            };
            if let Some(shown) = shown {
                next.keep_viewer(shown);
                let last = std::mem::replace(shown, next);
                self.keep_cells(self.version, last);
                return;
            }
        }
    }

    /// The comparison for commands in the tab in front. In a list of files
    /// it is the one with the cursor.
    pub(in crate::workbench) fn front_comparison(&self) -> Option<&DiffEditor> {
        match self.active_multi_diff() {
            Some(page) => page.list.chosen(),
            None => self.active_comparison(),
        }
    }

    pub(in crate::workbench) fn comparison_language(&self, uri: &str) -> (Option<PathBuf>, &str) {
        let path = place(uri);
        let open = path
            .as_deref()
            .and_then(|path| self.index(path))
            .and_then(|ix| self.tabs[ix].doc());
        let language = match (open, &path) {
            (Some(doc), _) => doc.language(),
            (None, Some(path)) => document::language(path),
            (None, None) => document::language(Path::new(uri)),
        };
        (path, language)
    }

    /// The options for a comparison with this modified side.
    pub(in crate::workbench) fn diff_options(&self, modified: &str) -> Options {
        let (path, language) = self.comparison_language(modified);
        // The key for wrapping changes what the setting says.
        let wraps = self.settings.wraps(path.as_deref(), language) != self.wrap;
        Options::new(&self.settings, path.as_deref(), language, wraps)
    }

    /// Whether all files of a list have the line between their sides at one place.
    pub(super) fn syncs_splits(&self) -> bool {
        self.settings
            .get(options::SYNC, "")
            .as_bool()
            .unwrap_or(true)
    }

    /// Whether the comparison in front shows only a moved block.
    pub(super) fn compares_move(&self) -> bool {
        let front = self.front_comparison();
        front.is_some_and(|diff| diff.state.model().compared.is_some())
    }

    /// Escape in one of the texts ends the comparison of one block.
    pub(in crate::workbench) fn escape_move(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        let ends = key.key == "escape"
            && !key.modifiers.modified()
            && self.compares_move()
            && self.compared_side(w, cx).is_some();
        if ends {
            self.comparison_command(LEAVE_MOVE, None, w, cx);
        }
        ends
    }

    /// What counts as a change in this file.
    pub(in crate::workbench) fn diff_rules(&self, path: &Path) -> Rules {
        let uri = url::Url::from_file_path(path).map_or_else(|()| String::new(), String::from);
        self.diff_options(&uri).rules
    }

    /// The `when` names that tell about comparisons.
    pub(in crate::workbench) fn comparison_context(
        &self,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let shows_text = |diff: &&DiffEditor| diff.cells.is_none();
        let active = self.active_comparison().filter(shows_text);
        let is = |test: fn(&DiffEditor) -> bool| active.is_some_and(test);
        [
            (
                "textCompareEditorVisible",
                self.visible_comparison().filter(shows_text).is_some(),
            ),
            ("textCompareEditorActive", active.is_some()),
            ("inDiffEditor", active.is_some()),
            (
                "diffEditorHasChanges",
                is(|diff| !diff.state.model().changes.is_empty()),
            ),
            (
                "diffEditorInlineMode",
                is(|diff| diff.state.layout() == Layout::Unified),
            ),
            (
                "diffEditorRenderSideBySideInlineBreakpointReached",
                is(DiffEditor::narrow),
            ),
            (
                "diffEditorAutomaticRenderSideBySide",
                !is(DiffEditor::narrow),
            ),
            ("diffEditorModifiedWritable", is(DiffEditor::writable)),
            ("activeCompareEditorCanSwap", is(DiffEditor::can_swap)),
            // Neither side of a comparison is typed in, and these views do not exist.
            ("diffEditorOriginalWritable", false),
            (
                "diffEditorTemporaryInlineMode",
                is(DiffEditor::keeps_column),
            ),
            ("comparingMovedCode", self.compares_move()),
            ("isInDiffEditor", self.compares_in_front()),
            (
                "accessibleDiffViewerVisible",
                self.diff_viewer_focus().is_some(),
            ),
        ]
        .into_iter()
        .chain(self.cells_context())
    }

    /// The layouts and options of the comparison in front, for a menu.
    pub(in crate::workbench) fn comparison_menu(&self, menu: NativeMenu) -> NativeMenu {
        let Some(diff) = self.front_comparison() else {
            return menu;
        };
        if diff.cells.is_some() {
            let id = "notebook.diff.switchToText";
            return menu.menu("Open Text Diff Editor", Box::new(Cmd(id)));
        }
        let options = diff.state.options.get();
        let kept = diff.keeps_column();
        let view = toolbar::menu(NativeMenu::new(), options, diff.narrow(), kept);
        let mut menu = menu.submenu("Diff View", view);
        if self.diff_viewer_focus().is_none() {
            menu = menu.menu("Open Accessible Diff Viewer", Box::new(Cmd(viewer::NEXT)));
        }
        menu = menu.menu_with_check(
            "Show Leading/Trailing Whitespace Differences",
            !options.rules.ignore_trim_whitespace,
            Box::new(Cmd(WHITESPACE)),
        );
        // A list of files always hides them.
        if self.active_multi_diff().is_none() {
            menu = menu.menu_with_check(
                "Collapse Unchanged Regions",
                options.hide.is_some(),
                Box::new(Cmd(COLLAPSE)),
            );
            if diff.can_swap() {
                menu = menu.menu("Swap Left and Right Side", Box::new(Cmd(SWAP)));
            }
        }
        menu.menu("Toggle Word Wrap", Box::new(Cmd("wrap")))
    }

    /// Whether the command palette offers a command.
    pub(in crate::workbench) fn comparison_available(&self, id: &str) -> bool {
        let shows_text = |diff: &&DiffEditor| diff.cells.is_none();
        if viewer::handles(id) {
            return self.front_comparison().filter(shows_text).is_some();
        }
        let active = self.active_comparison().filter(shows_text);
        let visible = self.visible_comparison().filter(shows_text);
        match ALL.iter().find(|(own, _)| *own == id) {
            None => true,
            Some((_, false)) => false,
            Some((SWAP, _)) => active.is_some_and(DiffEditor::can_swap),
            Some((NEXT | PREVIOUS, _)) => self.active_multi_diff().is_none() && visible.is_some(),
            Some(_) => self.front_comparison().filter(shows_text).is_some(),
        }
    }

    /// Run a command for one comparison, or for the one in front.
    pub(in crate::workbench) fn comparison_command(
        &mut self,
        id: &str,
        version: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if version.is_none() && self.active_multi_diff().is_some() {
            match id {
                NEXT => return self.multi_diff_command(many::commands::NEXT, None, w, cx),
                PREVIOUS => return self.multi_diff_command(many::commands::PREVIOUS, None, w, cx),
                SWAP => return,
                _ => {}
            }
        }
        let diff = match (version, id) {
            (Some(version), _) => self.comparison(version),
            _ if self.active_multi_diff().is_some() => self.front_comparison(),
            (_, SWITCH | COLLAPSE_ALL | SHOW_ALL | REVERT | OPEN_SIDE) => self.active_comparison(),
            _ => self.visible_comparison(),
        };
        let Some(diff) = diff else { return };
        let version = diff.version;
        if diff.cells.is_some() {
            self.compared_command(id, version, w, cx);
            return;
        }
        let state = diff.state.clone();
        if matches!(id, NEXT | PREVIOUS) && self.turn_diff_viewer(version, id == NEXT, cx) {
            return;
        }
        let options = state.options.get();
        let synced = self.syncs_splits();
        let mut set = |key: &str, value: Value| self.set_comparison_option(version, key, value, cx);
        let done = match id {
            TOGGLE_INLINE => set(options::SIDE_BY_SIDE, json!(!options.side_by_side)),
            INLINE => set(options::SIDE_BY_SIDE, json!(false)),
            SIDE_BY_SIDE => set(options::SIDE_BY_SIDE, json!(true))
                .and_then(|()| set(options::AUTOMATIC, json!(false))),
            AUTOMATIC => {
                state.steady.borrow().release();
                set(options::SIDE_BY_SIDE, json!(true))
                    .and_then(|()| set(options::AUTOMATIC, json!(true)))
            }
            SPACE => set(options::AUTOMATIC, json!(!options.automatic)),
            WHITESPACE => {
                let ignored = options.rules.ignore_trim_whitespace;
                set(options::IGNORE_WHITESPACE, json!(!ignored))
            }
            COLLAPSE => set(options::HIDE_UNCHANGED, json!(options.hide.is_none())),
            MOVES => set(options::MOVES, json!(!options.rules.moves)),
            SYNC => set(options::SYNC, json!(!synced)),
            NO_LIMIT => set(options::TIME, json!(0)),
            _ => Ok(()),
        };
        if let Err(error) = done {
            let error = format!("Could not change the comparison. {error:#}");
            return self.message("error", error, cx);
        }
        match id {
            NEXT | PREVIOUS => {
                if let Some(diff) = self.comparison(version) {
                    diff.aim(id == NEXT, cx);
                }
                state.navigate(id == NEXT);
                let model = state.model();
                if let Some(change) = model.changes.get(state.current.get()) {
                    let (old, new) = change.ranges();
                    self.signal(Signal::of_change(&old, &new), cx);
                }
                if let Some(diff) = self.comparison(version) {
                    diff.follow_change(cx);
                    // Readers know the text of an editor, but not its changes.
                    let words = diff.is_live().then(|| diff.spoken_line(cx));
                    if let Some(words) = words.flatten() {
                        self.announce(words, cx);
                    }
                }
            }
            LEAVE_MOVE => {
                state.leave_move();
            }
            COLLAPSE_ALL | SHOW_ALL => {
                for region in &mut state.regions.borrow_mut().list {
                    if id == SHOW_ALL {
                        region.show();
                    } else {
                        region.collapse();
                    }
                }
            }
            SWITCH | OTHER => state.side.set(state.side.get().other()),
            PRIMARY => state.side.set(Side::New),
            SECONDARY => state.side.set(Side::Old),
            REVERT => self.revert_comparison_change(version, state.current.get(), w, cx),
            OPEN_SIDE => self.open_comparison_side(version, w, cx),
            SWAP => self.swap_comparison(version),
            _ => {}
        }
        if matches!(id, SWITCH | PRIMARY | SECONDARY | OTHER)
            && let Some(ix) = self
                .tabs
                .iter()
                .position(|tab| matches!(tab, Tab::Diff(diff, _) if diff.version == version))
            && self.entrance(ix, w, cx) != self.active
        {
            self.activate(ix, w, cx);
        }
        cx.notify();
    }

    /// Write a setting where it is set already, for the language too.
    pub(in crate::workbench) fn set_comparison_option(
        &mut self,
        version: u64,
        key: &str,
        value: Value,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let Some(diff) = self.comparison(version) else {
            return Ok(());
        };
        let section = format!("[{}]", self.comparison_language(&diff.modified).1);
        let named = |layer: &Value| layer.get(&section).is_some_and(|s| s.get(key).is_some());
        let settings = &self.settings;
        if named(&settings.workspace) {
            self.write_setting(true, &[&section, key], value, cx)
        } else if named(&settings.user) {
            self.write_setting(false, &[&section, key], value, cx)
        } else {
            let workspace = settings.workspace.get(key).is_some();
            self.write_preference(workspace, key, value, cx)
        }
    }

    fn open_comparison_side(&mut self, version: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let uri = match diff.state.side.get() {
            Side::Old => &diff.original,
            Side::New => &diff.modified,
        };
        match file_uri(uri) {
            Some(path) => {
                self.open_file(&path, None, w, cx);
            }
            None => self.message(
                "info",
                "This side of the comparison is not a file that can be opened.",
                cx,
            ),
        }
    }

    fn swap_comparison(&mut self, version: u64) {
        let Some(diff) = self.comparison(version).filter(|diff| diff.can_swap()) else {
            return;
        };
        let mut next = diff.swapped();
        next.encoding = match next.modified_path().map(|path| self.revert_target(&path)) {
            Some(Ok(target)) => target.format,
            _ => diff.encoding,
        };
        self.replace_comparison(version, next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(name: &str) -> String {
        url::Url::from_file_path(std::env::temp_dir().join(name))
            .unwrap()
            .into()
    }

    #[test]
    fn sides_are_files_or_stand_for_one() {
        let path = std::env::temp_dir().join("a b.rs");
        let file = uri("a b.rs");
        assert_eq!(file_uri(&file), Some(path.clone()));
        assert_eq!(place(&file), Some(path.clone()));
        let index = file.replacen("file:", "code-gpui-index:", 1);
        assert_eq!(file_uri(&index), None);
        assert_eq!(place(&index), Some(path.clone()));
        assert_eq!(place(&format!("{index}?ref=HEAD")), Some(path));
        assert_eq!(file_uri(&format!("{file}?ref=HEAD")), None);
        assert_eq!(place("untitled"), None);
    }

    #[test]
    fn two_files_change_places() {
        let prepared = Prepared::new("a\nb\n".into(), "a\n".into());
        let mut diff = DiffEditor::new("x ↔ y".into(), uri("x"), uri("y"), prepared);
        assert!(diff.can_swap());
        let next = diff.swapped();
        assert_eq!(next.title, "y ↔ x");
        assert_eq!((next.original, next.modified), (uri("y"), uri("x")));
        let model = next.state.model();
        assert_eq!((model.removed, model.added), (0, 1));
        diff.original = diff.original.replacen("file:", "code-gpui-saved:", 1);
        assert!(!diff.can_swap());
    }

    #[test]
    fn every_command_has_a_title_and_works_only_in_comparisons() {
        for (id, _) in ALL {
            let mut own = crate::workbench::COMMANDS.iter().filter(|c| c.0 == *id);
            assert!(own.next().is_some_and(|c| !c.1.is_empty()), "{id}");
            assert!(own.next().is_none(), "{id}");
            assert_eq!(key_context(id), Some("Comparison"));
        }
        assert!(!handles(NO_LIMIT) && key_context("wrap").is_none());
    }
}
