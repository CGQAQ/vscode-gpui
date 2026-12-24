//! The commands of comparisons of notebooks. They are in menus, on buttons and
//! on keys, and not in the palette, as in VS Code.
use super::*;
use crate::workbench::locale::NativeMenu;

pub(super) const NEXT: &str = "notebook.diff.action.next";
pub(super) const PREVIOUS: &str = "notebook.diff.action.previous";
pub(super) const OPEN_FILE: &str = "notebook.diff.openFile";
pub(super) const AS_TEXT: &str = "notebook.diff.switchToText";
pub(super) const COLLAPSE: &str = "notebook.diff.cell.toggleCollapseUnchangedRegions";
pub(super) const WHITESPACE: &str = "notebook.toggle.diff.cell.ignoreTrimWhitespace";
pub(super) const INLINE: &str = "notebook.diff.inline.toggle";
pub(super) const OUTPUTS: &str = "notebook.diff.showOutputs";
pub(super) const METADATA: &str = "notebook.diff.showMetadata";
pub(super) const RENDERING: &str = "notebook.diff.cell.switchOutputRenderingStyleToText";
pub(super) const REVERT_ALL: &str = "notebook.diff.revertMetadata";
pub(super) const REVERT_INPUT: &str = "notebook.diff.cell.revertInput";
pub(super) const REVERT_METADATA: &str = "notebook.diff.cell.revertMetadata";
pub(super) const REVERT_OUTPUTS: &str = "notebook.diff.cell.revertOutputs";

pub(super) const SHOW_UNCHANGED: &str = "notebook.diffEditor.showUnchangedCells";
pub(super) const HIDE_UNCHANGED: &str = "notebook.diffEditor.hideUnchangedCells";
pub(super) const GO_TO_CELL: &str = "notebook.diffEditor.2.goToCell";
// VS Code has a second editor for the same, whose commands have other names.
const REVERT_INPUT_2: &str = "notebook.diffEditor.2.cell.revertInput";
const REVERT_METADATA_2: &str = "notebook.diffEditor.2.cell.revertMetadata";
const REVERT_OUTPUTS_2: &str = "notebook.diffEditor.2.cell.revertOutputs";

pub(super) const HIDE_OUTPUTS: &str = "notebook.diff.ignoreOutputs";
pub(super) const HIDE_METADATA: &str = "notebook.diff.ignoreMetadata";
/// The setting that offers the inline view.
pub(super) const OFFERS_INLINE: &str = "notebook.diff.experimental.toggleInline";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    ["notebook.diff.", "notebook.diffEditor."]
        .iter()
        .any(|start| id.starts_with(start))
        || id == WHITESPACE
}

/// The part of a cell that a command brings back.
fn reverts(id: &str) -> Option<&'static str> {
    Some(match id {
        REVERT_INPUT | REVERT_INPUT_2 => "input",
        REVERT_METADATA | REVERT_METADATA_2 => "metadata",
        REVERT_OUTPUTS | REVERT_OUTPUTS_2 => "outputs",
        REVERT_ALL => "notebook",
        _ => return None,
    })
}

impl Workbench {
    /// Run a command for the comparison of notebooks in front.
    pub(in crate::workbench) fn cells_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let diff = self.visible_comparison();
        if let Some(version) = diff.map(|diff| diff.version) {
            self.compared_command(id, version, w, cx);
        }
    }

    /// Whether the active comparison can show both cells and text.
    pub(in crate::workbench) fn toggles_cells(&self) -> bool {
        self.active_comparison()
            .is_some_and(|diff| diff.cells.is_some() || diff.as_text)
    }

    pub(in crate::workbench) fn toggle_cells(&mut self, cx: &mut Context<Self>) {
        let diff = self.active_comparison();
        if let Some((version, as_text)) = diff.map(|diff| (diff.version, diff.as_text)) {
            self.compare_as_text(version, !as_text);
            cx.notify();
        }
    }

    pub(super) fn hides_compared(&self, diff: &DiffEditor, key: &str) -> bool {
        let path = path_of(&diff.modified);
        self.settings.at(path.as_deref(), key, "") == true
    }

    /// The `when` names that tell about comparisons of notebooks.
    pub(in crate::workbench) fn cells_context(&self) -> [(&'static str, bool); 2] {
        let cells = (self.active_comparison()).and_then(|diff| diff.cells.as_ref());
        let (has, hidden) = cells.map_or((false, false), |cells| cells.unchanged());
        [
            ("notebook.diffEditor.hasUnchangedCells", has),
            ("notebook.diffEditor.unchangedCellsAreHidden", hidden),
        ]
    }

    /// Run a command for a comparison of notebooks. Returns false for commands
    /// that only make sense for text.
    pub(in crate::workbench) fn compared_command(
        &mut self,
        id: &str,
        version: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(diff) = self.comparison(version) else {
            return false;
        };
        let Some(cells) = &diff.cells else {
            return false;
        };
        let change = match id {
            NEXT | diff::commands::NEXT => Some(true),
            PREVIOUS | diff::commands::PREVIOUS => Some(false),
            _ => None,
        };
        let options = self.diff_options(&diff.modified);
        let toggled = match id {
            OUTPUTS => Some((HIDE_OUTPUTS, !self.hides_compared(diff, HIDE_OUTPUTS))),
            METADATA => Some((HIDE_METADATA, !self.hides_compared(diff, HIDE_METADATA))),
            COLLAPSE | diff::commands::COLLAPSE => {
                Some((diff::options::HIDE_UNCHANGED, !options.collapses()))
            }
            WHITESPACE | diff::commands::WHITESPACE => Some((
                diff::options::IGNORE_WHITESPACE,
                !options.rules.ignore_trim_whitespace,
            )),
            _ => None,
        };
        if let Some((key, value)) = toggled {
            if let Err(error) = self.set_comparison_option(version, key, json!(value), cx) {
                let text = format!("Could not change the comparison. {error:#}");
                self.message("error", text, cx);
            }
        } else if let Some(part) = reverts(id) {
            let of_cell = match (&cells.current, &cells.shown) {
                (Some(Row::Cell(index)), Some(_)) => Some(*index),
                _ => None,
            };
            let item = if part == "notebook" { Some(0) } else { of_cell };
            let round = cells.shown.as_ref().map(|shown| shown.round);
            if !diff.writable() {
                self.message("info", "This comparison cannot change a notebook.", cx);
            } else if let (Some(item), Some(round)) = (item, round) {
                self.send(
                    json!({"type":"notebook", "op":"revert", "version":version, "round":round,
                    "item":item, "part":part}),
                );
            }
        } else if let Some(next) = change {
            if let Some(cells) = self.cells_mut(version) {
                cells.go(next);
            }
        } else {
            match id {
                AS_TEXT => self.compare_as_text(version, true),
                INLINE => {
                    if let Some(cells) = self.cells_mut(version) {
                        cells.inline = !cells.inline;
                        cells.list.state.remeasure();
                    }
                }
                SHOW_UNCHANGED | HIDE_UNCHANGED => {
                    if let Some(cells) = self.cells_mut(version) {
                        cells.show_unchanged(id == SHOW_UNCHANGED);
                    }
                }
                GO_TO_CELL => {
                    let place = match (&cells.current, &cells.shown) {
                        (Some(Row::Cell(index)), Some(shown)) => shown.pairs[*index].place.0,
                        _ => None,
                    };
                    if let (Some(cell), Some(path)) = (place, diff.modified_path()) {
                        self.send(
                            json!({"type":"notebook", "op":"open", "path":path, "cell":cell}),
                        );
                    }
                }
                RENDERING => {
                    let cells = self.cells_mut(version);
                    if let Some(cells) = cells
                        && let (Some(Row::Cell(index)), Some(shown)) =
                            (&cells.current, &mut cells.shown)
                    {
                        let pair = &mut shown.pairs[*index];
                        pair.look.as_text = Some(!pair.outputs_as_text());
                    }
                }
                OPEN_FILE | diff::commands::OPEN_SIDE => match diff.modified_path() {
                    Some(path) => {
                        self.open_file(&path, None, w, cx);
                    }
                    None => self.message("info", "This side of the comparison is not a file.", cx),
                },
                _ => return false,
            }
        }
        cx.notify();
        true
    }

    /// What the menu of a comparison of notebooks offers.
    pub(in crate::workbench) fn compared_menu(
        &self,
        diff: &DiffEditor,
        cells: &Cells,
    ) -> NativeMenu {
        let item = |menu: NativeMenu, id, on| {
            menu.menu_with_check(parts::title(id), on, Box::new(Cmd(id)))
        };
        let menu = item(
            NativeMenu::new(),
            METADATA,
            !self.hides_compared(diff, HIDE_METADATA),
        );
        let menu = item(menu, OUTPUTS, !self.hides_compared(diff, HIDE_OUTPUTS));
        if !self.hides_compared(diff, OFFERS_INLINE) {
            return menu;
        }
        item(menu.separator(), INLINE, cells.inline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_a_title_and_its_own_keys() {
        let ids = [
            NEXT,
            PREVIOUS,
            OPEN_FILE,
            AS_TEXT,
            COLLAPSE,
            WHITESPACE,
            INLINE,
            OUTPUTS,
            METADATA,
            RENDERING,
            REVERT_ALL,
            REVERT_INPUT,
            REVERT_METADATA,
            REVERT_OUTPUTS,
            SHOW_UNCHANGED,
            HIDE_UNCHANGED,
            GO_TO_CELL,
            REVERT_INPUT_2,
            REVERT_METADATA_2,
            REVERT_OUTPUTS_2,
        ];
        for id in ids {
            let mut rows = COMMANDS.iter().filter(|row| row.0 == id);
            assert!(rows.next().is_some_and(|row| !row.1.is_empty()), "{id}");
            assert!(rows.next().is_none(), "{id}");
            assert!(handles(id) && !crate::workbench::notebook::handles(id));
            let context = diff::commands::key_context(id);
            assert_eq!(context, Some("NotebookComparison"));
        }
        let all = COMMANDS.iter().filter(|row| handles(row.0)).count();
        assert_eq!(all, ids.len());
        assert!(!handles("notebook.cell.execute"));
    }
}
