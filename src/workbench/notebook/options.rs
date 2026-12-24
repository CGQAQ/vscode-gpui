//! Settings of notebooks. A missing or odd value means VS Code's default.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Side {
    Left,
    Right,
    Hidden,
}

/// When something is on a cell that is not selected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shows {
    Always,
    Hover,
    Never,
}

/// How far to scroll for the next cell after running one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reveal {
    Whole,
    FirstLine,
    No,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Options {
    /// Line numbers in cells that have no choice of their own.
    pub lines: bool,
    /// Buttons that insert cells, between them and in the toolbar.
    pub between: bool,
    pub in_toolbar: bool,
    pub toolbar: bool,
    /// Whether those between cells are at the left and only for code.
    pub insert_left: bool,
    pub labels: Labels,
    pub cell_tools: Side,
    /// The buttons of a cell, and the arrow of a section that is open.
    pub tools: Shows,
    pub arrows: Shows,
    /// Whether selected cells have a frame instead of a line.
    pub framed: bool,
    pub compact: bool,
    /// Whether a mouse can move cells.
    pub drags: bool,
    /// Whether cells say how their last run went, and when it was.
    pub says_runs: bool,
    pub says_when: bool,
    /// Whether running the cells above and below is in a menu.
    pub run_menu: bool,
    /// Whether Up and Down leave the text of a cell.
    pub leaves_cell: bool,
    pub reveal: Reveal,
    /// How many lines of text an output shows.
    pub text_lines: usize,
    pub scrolls: bool,
    pub wraps: bool,
    /// Whether paths of files in outputs are links.
    pub links_files: bool,
    /// Whether errors show their stack only on request.
    pub short_errors: bool,
    /// The button beside an output for its menu.
    pub output_button: bool,
    pub asks_to_delete: bool,
    /// Whether headings that stay in view are indented by their level.
    pub indents_headings: bool,
}

impl settings::Settings {
    /// The indentation in cells. Notebooks can have their own.
    pub(in crate::workbench) fn cell_indentation(
        &self,
        path: Option<&Path>,
        language: &str,
    ) -> document::indentation::Defaults {
        let own = self.merged(path, "notebook.editorOptionsCustomizations");
        let size = |key| {
            let size = own.get(key).and_then(Value::as_u64)?;
            Some(size.clamp(1, 32) as usize)
        };
        let mut defaults = self.indentation(path, language);
        defaults.fixed = document::indentation::Fixed {
            tab_size: size("editor.tabSize"),
            indent_size: size("editor.indentSize"),
            insert_spaces: own.get("editor.insertSpaces").and_then(Value::as_bool),
        };
        defaults
    }

    pub(super) fn notebook(&self, path: Option<&Path>, view_type: &str) -> Options {
        let get = |key: &str| self.at(path, key, "");
        let insert = get("notebook.insertToolbarLocation").as_str();
        let insert = insert.unwrap_or("both");
        let places = self.merged(path, "notebook.cellToolbarLocation");
        let place = get("notebook.cellToolbarLocation").as_str().or_else(|| {
            let place = places.get(view_type).or_else(|| places.get("default"));
            place.and_then(Value::as_str)
        });
        Options {
            lines: get("notebook.lineNumbers") == "on",
            between: !matches!(insert, "notebookToolbar" | "hidden"),
            in_toolbar: !matches!(insert, "betweenCells" | "hidden"),
            toolbar: get("notebook.globalToolbar") != false,
            insert_left: get("notebook.experimental.insertToolbarAlignment") == "left",
            labels: Labels::read(get("notebook.globalToolbarShowLabel")),
            cell_tools: match place {
                Some("left") => Side::Left,
                Some("hidden") => Side::Hidden,
                _ => Side::Right,
            },
            tools: match get("notebook.cellToolbarVisibility") == "hover" {
                true => Shows::Hover,
                false => Shows::Never,
            },
            arrows: match get("notebook.showFoldingControls").as_str() {
                Some("always") => Shows::Always,
                Some("never") => Shows::Never,
                _ => Shows::Hover,
            },
            framed: get("notebook.cellFocusIndicator") == "border",
            compact: get("notebook.compactView") != false,
            drags: get("notebook.dragAndDropEnabled") != false,
            says_runs: get("notebook.showCellStatusBar") != "hidden",
            says_when: get("notebook.cellExecutionTimeVerbosity") == "verbose",
            run_menu: get("notebook.consolidatedRunButton") == true,
            leaves_cell: get("notebook.navigation.allowNavigateToSurroundingCells") != false,
            reveal: match get("notebook.scrolling.revealNextCellOnExecute").as_str() {
                Some("firstLine") => Reveal::FirstLine,
                Some("none") => Reveal::No,
                _ => Reveal::Whole,
            },
            text_lines: get("notebook.output.textLineLimit")
                .as_u64()
                .map_or(30, |lines| lines.clamp(1, 10_000) as usize),
            scrolls: get("notebook.output.scrolling") == true,
            wraps: get("notebook.output.wordWrap") == true,
            links_files: get("notebook.output.linkifyFilePaths") != false,
            short_errors: get("notebook.output.minimalErrorRendering") == true,
            output_button: get("notebook.consolidatedOutputButton") != false,
            asks_to_delete: get("notebook.confirmDeleteRunningCell") != false,
            indents_headings: get("notebook.stickyScroll.mode") != "flat",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_can_have_another_indentation_than_files() {
        let mut settings = settings::Settings {
            user: json!({"editor.tabSize": 3}),
            ..Default::default()
        };
        let of = |settings: &settings::Settings| {
            let indent = settings
                .cell_indentation(None, "python")
                .resolve("a:\n     b");
            (indent.tab_size, indent.step(), indent.insert_spaces)
        };
        // The text of a cell counts more than the settings for files.
        assert_eq!(of(&settings), (5, 5, true));
        settings.user["notebook.editorOptionsCustomizations"] =
            json!({"editor.tabSize": 2, "editor.indentSize": 2, "editor.insertSpaces": false});
        assert_eq!(of(&settings), (2, 2, false));
        assert_eq!(settings.tab_size(None, "python").tab_size, 3);
        settings.user["notebook.editorOptionsCustomizations"] = json!({"editor.tabSize": "x"});
        assert_eq!(of(&settings), (5, 5, true));
    }

    #[test]
    fn options_follow_the_settings_and_the_kind_of_notebook() {
        let mut settings = settings::Settings::default();
        let options = settings.notebook(None, "jupyter-notebook");
        assert!(!options.lines && options.between && options.in_toolbar && options.toolbar);
        assert_eq!(options.cell_tools, Side::Right);
        assert_eq!((options.reveal, options.text_lines), (Reveal::Whole, 30));
        assert!(options.leaves_cell && options.asks_to_delete);
        assert!(!options.run_menu && !options.scrolls && !options.wraps);
        assert!(options.links_files && options.output_button && !options.short_errors);
        assert_eq!(
            (options.tools, options.arrows),
            (Shows::Never, Shows::Hover)
        );
        assert!(options.compact && options.drags && !options.framed);
        assert!(!options.insert_left && options.labels == Labels::Always);
        assert!(options.says_runs && !options.says_when);
        settings.user = json!({
            "notebook.lineNumbers": "on",
            "notebook.insertToolbarLocation": "notebookToolbar",
            "notebook.cellToolbarLocation": {"default": "left", "jupyter-notebook": "hidden"},
            "notebook.scrolling.revealNextCellOnExecute": "firstLine",
            "notebook.output.textLineLimit": 0,
            "notebook.cellToolbarVisibility": "hover",
            "notebook.showFoldingControls": "always",
            "notebook.cellFocusIndicator": "border",
            "notebook.compactView": false,
            "notebook.dragAndDropEnabled": false,
            "notebook.showCellStatusBar": "hidden",
            "notebook.cellExecutionTimeVerbosity": "verbose",
            "notebook.globalToolbarShowLabel": "dynamic",
            "notebook.experimental.insertToolbarAlignment": "left",
        });
        let options = settings.notebook(None, "jupyter-notebook");
        assert_eq!(
            (options.tools, options.arrows),
            (Shows::Hover, Shows::Always)
        );
        assert!(!options.compact && !options.drags && options.framed);
        assert!(!options.says_runs && options.says_when);
        assert!(options.insert_left && options.labels == Labels::Dynamic);
        assert!(options.lines && !options.between && options.in_toolbar);
        assert_eq!(options.cell_tools, Side::Hidden);
        assert_eq!((options.reveal, options.text_lines), (Reveal::FirstLine, 1));
        assert_eq!(settings.notebook(None, "other").cell_tools, Side::Left);
        settings.user = json!({
            "notebook.insertToolbarLocation": "hidden",
            "notebook.cellToolbarLocation": "left",
            "notebook.output.textLineLimit": "many",
        });
        let options = settings.notebook(None, "other");
        assert!(!options.between && !options.in_toolbar);
        assert_eq!((options.cell_tools, options.text_lines), (Side::Left, 30));
    }
}
