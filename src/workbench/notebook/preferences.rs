//! The settings of notebooks in the Settings editor.
use super::*;
use host::Preference;

/// The key, a title, help and the values. The first one is the usual value.
type Row = (&'static str, &'static str, &'static str, Vec<Value>);

fn rows() -> Vec<Row> {
    let on = || vec![json!(true), json!(false)];
    let off = || vec![json!(false), json!(true)];
    vec![
        (
            interactive::ALWAYS_SCROLL,
            "Interactive Window · Always Scroll On New Cell",
            "Always scroll to the output of what ran last. Otherwise the window only scrolls if its end was already on the screen.",
            on(),
        ),
        (
            interactive::ASKS,
            "Interactive Window · Prompt To Save On Close",
            "Ask whether to save an interactive window when you close it. A change counts for windows that open later.",
            off(),
        ),
        (
            interactive::WITH_SHIFT,
            "Interactive Window · Execute With Shift Enter",
            "Run the text in the box of an interactive window with Shift+Enter, so that Enter starts a new line.",
            off(),
        ),
        (
            interactive::HINT,
            "Interactive Window · Show Execution Hint",
            "Show in the empty box of an interactive window which key runs its text.",
            on(),
        ),
        (
            interactive::COLLAPSE,
            "Interactive Window · Collapse Cell Input Code",
            "Collapse the code of new cells in interactive windows: always, never, or only that of cells that an extension adds.",
            vec![json!("fromEditor"), json!("always"), json!("never")],
        ),
        (
            repls::READS,
            "Accessibility · REPL Editor · Read Last Execution Output",
            "Let a screen reader say the output when code in a REPL or an interactive window has run.",
            on(),
        ),
        (
            repls::GOES,
            "Accessibility · REPL Editor · Auto Focus REPL Execution",
            "With a screen reader, go to the box of a REPL when code runs in it, go to the cell that runs, or stay.",
            vec![json!("input"), json!("lastExecution"), json!("none")],
        ),
        (
            "notebook.variablesView",
            "Notebook · Variables View",
            "Show the variables of a notebook in Run and Debug, if its kernel tells them. A REPL shows them always. Turning this off counts from the next start.",
            off(),
        ),
        (
            "notebook.inlineValues",
            "Notebook · Inline Values",
            "Show values at the ends of lines when a cell has run: always, or with auto only those of an extension for the language.",
            vec![json!("off"), json!("on"), json!("auto")],
        ),
        (
            "notebook.lineNumbers",
            "Notebook · Line Numbers",
            "Show line numbers in the cells of a notebook.",
            vec![json!("off"), json!("on")],
        ),
        (
            "notebook.insertToolbarLocation",
            "Notebook · Insert Toolbar Location",
            "Where to show the buttons that insert a cell: between the cells, in the toolbar of the notebook, in both places or nowhere.",
            vec![
                json!("both"),
                json!("betweenCells"),
                json!("notebookToolbar"),
                json!("hidden"),
            ],
        ),
        (
            "notebook.globalToolbar",
            "Notebook · Global Toolbar",
            "Show a toolbar above the cells.",
            on(),
        ),
        (
            "notebook.globalToolbarShowLabel",
            "Notebook · Global Toolbar Show Label",
            "Show the names of the buttons in this toolbar: always, never, or as many as there is room for. Without names there is no button for Markdown.",
            vec![json!("always"), json!("never"), json!("dynamic")],
        ),
        (
            "notebook.experimental.insertToolbarAlignment",
            "Notebook › Experimental: Insert Toolbar Alignment",
            "Show the buttons between cells in the middle, or only one for code at the left.",
            vec![json!("center"), json!("left")],
        ),
        (
            layout::GUIDED,
            "Notebook › Experimental: Open Getting Started",
            "Offer a walkthrough with layouts for notebooks. It opens beside the first notebook.",
            off(),
        ),
        (
            "notebook.cellToolbarVisibility",
            "Notebook · Cell Toolbar Visibility",
            "When to show the buttons of a cell: on the selected one, or also on the one under the mouse.",
            vec![json!("click"), json!("hover")],
        ),
        (
            "notebook.cellFocusIndicator",
            "Notebook · Cell Focus Indicator",
            "Mark selected cells with a line at the left, or with a border around them.",
            vec![json!("gutter"), json!("border")],
        ),
        (
            "notebook.compactView",
            "Notebook · Compact View",
            "Have less space at the left of code cells.",
            on(),
        ),
        (
            "notebook.showFoldingControls",
            "Notebook · Show Folding Controls",
            "When to show the arrow that folds a section: under the mouse and on the selected cell, always or never.",
            vec![json!("mouseover"), json!("always"), json!("never")],
        ),
        (
            "notebook.dragAndDropEnabled",
            "Notebook · Drag And Drop Enabled",
            "Move cells by dragging their heading.",
            on(),
        ),
        (
            "notebook.cellExecutionTimeVerbosity",
            "Notebook · Cell Execution Time Verbosity",
            "Show how long the last run of a cell took, or also when it was.",
            vec![json!("default"), json!("verbose")],
        ),
        (
            "notebook.diff.enablePreview",
            "Notebook · Diff: Enable Preview",
            "Compare two versions of a notebook cell by cell instead of as text. With a screen reader they are always compared as text.",
            on(),
        ),
        (
            "notebook.diff.overviewRuler",
            "Notebook · Diff: Overview Ruler",
            "Show a ruler with all changes beside the cells when two versions of a notebook are compared.",
            off(),
        ),
        (
            "notebook.diff.ignoreMetadata",
            "Notebook · Diff: Ignore Metadata",
            "Leave out the metadata of the notebook and of its cells when two versions are compared.",
            off(),
        ),
        (
            "notebook.diff.ignoreOutputs",
            "Notebook · Diff: Ignore Outputs",
            "Leave out the outputs of cells when two versions of a notebook are compared.",
            off(),
        ),
        (
            "notebook.diff.experimental.toggleInline",
            "Notebook · Diff › Experimental: Toggle Inline",
            "Offer an inline view in the menu of comparisons of notebooks.",
            off(),
        ),
        (
            "notebook.consolidatedRunButton",
            "Notebook · Consolidated Run Button",
            "Put the commands that run the cells above or below in a menu beside Run.",
            off(),
        ),
        (
            "notebook.navigation.allowNavigateToSurroundingCells",
            "Notebook · Allow Navigate To Surrounding Cells",
            "Up and Down go on to the next cell at the ends of a cell's text.",
            on(),
        ),
        (
            "notebook.scrolling.revealNextCellOnExecute",
            "Notebook · Reveal Next Cell On Execute",
            "How far to scroll for the next cell when you run one with Shift+Enter.",
            vec![json!("fullCell"), json!("firstLine"), json!("none")],
        ),
        (
            "notebook.output.scrolling",
            "Notebook · Output Scrolling",
            "Show long outputs in an area that scrolls.",
            off(),
        ),
        (
            "notebook.output.wordWrap",
            "Notebook · Output Word Wrap",
            "Wrap long lines of printed text.",
            off(),
        ),
        (
            "notebook.output.linkifyFilePaths",
            "Notebook · Output Linkify File Paths",
            "Make links of the paths of files in printed text.",
            on(),
        ),
        (
            "notebook.output.minimalErrorRendering",
            "Notebook · Output Minimal Error Rendering",
            "Only show the name and message of an error. Show Details opens the rest.",
            off(),
        ),
        (
            "notebook.consolidatedOutputButton",
            "Notebook · Consolidated Output Button",
            "Show a button with the actions of an output beside it. They are in its context menu too.",
            on(),
        ),
        (
            "notebook.outline.showMarkdownHeadersOnly",
            "Notebook · Outline Show Markdown Headers Only",
            "Leave out Markdown cells without a heading in the Outline view and in the lists of breadcrumbs.",
            on(),
        ),
        (
            "notebook.outline.showCodeCells",
            "Notebook · Outline Show Code Cells",
            "Show cells with code in the Outline view and in the lists of breadcrumbs.",
            off(),
        ),
        (
            "notebook.outline.showCodeCellSymbols",
            "Notebook · Outline Show Code Cell Symbols",
            "Show the symbols in code cells too. This needs notebook.outline.showCodeCells.",
            on(),
        ),
        (
            "notebook.breadcrumbs.showCodeCells",
            "Notebook · Breadcrumbs Show Code Cells",
            "Show the selected cell in the breadcrumbs if it has code.",
            on(),
        ),
        (
            "notebook.gotoSymbols.showAllSymbols",
            "Notebook · Goto Symbols Show All Symbols",
            "Go to Symbol offers the symbols in code cells, not only the cells.",
            on(),
        ),
        (
            "notebook.stickyScroll.enabled",
            "Notebook · Sticky Scroll Enabled",
            "Keep the headings of a section at the top while you scroll through its cells.",
            off(),
        ),
        (
            "notebook.stickyScroll.mode",
            "Notebook · Sticky Scroll Mode",
            "Whether headings at the top are indented by their level or flat.",
            vec![json!("indented"), json!("flat")],
        ),
        (
            "notebook.formatOnSave.enabled",
            "Notebook · Format On Save",
            "Format the cells of a notebook before it is saved.",
            off(),
        ),
        (
            "notebook.formatOnCellExecution",
            "Notebook · Format On Cell Execution",
            "Format a cell before it runs.",
            off(),
        ),
        (
            "notebook.insertFinalNewline",
            "Notebook · Insert Final Newline",
            "End the text of code cells with a line break when you save a notebook.",
            off(),
        ),
        (
            "notebook.confirmDeleteRunningCell",
            "Notebook · Confirm Delete Running Cell",
            "Ask before you delete a cell that runs.",
            on(),
        ),
        (
            "notebook.cellFailureDiagnostics",
            "Notebook · Cell Failure Diagnostics",
            "Mark the place in a cell where its run failed, if the kernel tells it. It is in the Problems view until the cell runs again or changes.",
            on(),
        ),
        (
            runs::PER_CELL,
            "Notebook · Undo Redo Per Cell",
            "Undo in the text of a cell takes back what was typed there. If this is off, all cells of a notebook have one list of steps, and Undo takes back the last one.",
            on(),
        ),
        (
            cursors::ENABLED,
            "Notebook · Multi Cursor: Enabled",
            "Experimental. Let Add Selection to Next Find Match and Select All Occurrences of Find Match go on in other cells. Typing, deleting and pasting then change all of them.",
            off(),
        ),
    ]
}

/// Settings that change how a notebook looks, and those only for its outputs.
const LAYOUT: &str = "\
    cellToolbarLocation showCellStatusBar cellExecutionTimeVerbosity diff.enablePreview \
    diff.overviewRuler cellToolbarVisibility undoRedoPerCell compactView cellFocusIndicator \
    insertToolbarLocation globalToolbar stickyScroll.enabled stickyScroll.mode \
    consolidatedOutputButton showFoldingControls dragAndDropEnabled consolidatedRunButton \
    globalToolbarShowLabel output.textLineLimit markup.fontSize markdown.lineHeight \
    output.lineHeight output.fontSize output.fontFamily output.scrolling output.wordWrap \
    formatOnSave.enabled insertFinalNewline find.filters markup.fontFamily \
    experimental.insertToolbarAlignment";
const OUTPUTS: &str = "\
    output.textLineLimit output.linkifyFilePaths output.minimalErrorRendering output.lineHeight \
    output.fontSize output.fontFamily output.scrolling output.wordWrap";

/// Whether a setting has a tag that VS Code gives to those of notebooks.
pub(in crate::workbench) fn has_tag(key: &str, tag: &str) -> bool {
    let keys = match tag {
        "notebooklayout" => LAYOUT,
        "notebookoutputlayout" => OUTPUTS,
        _ => return false,
    };
    let key = key.strip_prefix("notebook.");
    key.is_some_and(|key| keys.split_whitespace().any(|own| own == key))
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    rows()
        .into_iter()
        .map(|(key, title, help, choices)| Preference {
            key: key.into(),
            title: title.into(),
            help: help.into(),
            default: choices[0].clone(),
            kind: "native".into(),
            choices,
            scope: "window".into(),
            ..Default::default()
        })
        .chain(fonts::typed(vec![(
            "notebook.output.textLineLimit",
            "Notebook · Output Text Line Limit",
            "How many lines of a printed text to show. This is also the height of an output that scrolls.",
            json!(30),
            Some((1., 10_000.)),
        )]))
        .chain([Preference {
            key: "notebook.backup.sizeLimit".into(),
            title: "Notebook · Backup: Size Limit".into(),
            help: "Interactive windows and REPLs come back after a restart. If their outputs have more than this many kilobytes together, only the cells come back. 0 has no limit.".into(),
            default: json!(10_000),
            kind: "number".into(),
            minimum: Some(0.),
            scope: "window".into(),
            ..Default::default()
        }])
        .chain([Preference {
            key: "notebook.defaultFormatter".into(),
            title: "Notebook · Default Formatter".into(),
            help: "The ID of the extension that formats whole notebooks, if several can.".into(),
            kind: "string".into(),
            scope: "window".into(),
            ..Default::default()
        }, Preference {
            key: "notebook.codeActionsOnSave".into(),
            title: "Notebook · Code Actions On Save".into(),
            help: "Kinds of code actions to run when you save a notebook, such as source.fixAll for each cell or notebook.source.organizeImports for the whole notebook. An action that is set to never does not run as a part of others.".into(),
            default: json!({}),
            kind: "object".into(),
            collection: Some(Box::new(host::PreferenceCollection {
                entry: Some(Preference {
                    kind: "string".into(),
                    choices: vec![json!("explicit"), json!("never")],
                    ..Default::default()
                }),
                ..Default::default()
            })),
            scope: "window".into(),
            ..Default::default()
        }, Preference {
            key: "notebook.editorOptionsCustomizations".into(),
            title: "Notebook · Editor Options Customizations".into(),
            help: "Another indentation for cells than for files: editor.tabSize, editor.indentSize and editor.insertSpaces. Other options have no effect here.".into(),
            default: json!({}),
            kind: "object".into(),
            scope: "window".into(),
            ..Default::default()
        }, Preference {
            key: "notebook.cellToolbarLocation".into(),
            title: "Notebook · Cell Toolbar Location".into(),
            help: "Where to show the buttons of a cell: right, left or hidden. Add the type of a notebook to choose a place for it alone.".into(),
            default: json!({"default": "right"}),
            kind: "object".into(),
            collection: Some(Box::new(host::PreferenceCollection {
                entry: Some(Preference {
                    kind: "string".into(),
                    choices: vec![json!("right"), json!("left"), json!("hidden")],
                    ..Default::default()
                }),
                ..Default::default()
            })),
            scope: "window".into(),
            ..Default::default()
        }, Preference {
            key: "notebook.find.filters".into(),
            title: "Notebook · Find Filters".into(),
            help: "Where to look for text at first: in the source and the formatted text of Markdown cells, in the source of code cells and in outputs. With both kinds of Markdown, the text that a cell shows is searched.".into(),
            default: json!({"markupSource": true, "markupPreview": true, "codeSource": true, "codeOutput": true}),
            kind: "object".into(),
            collection: Some(settings::collection::switch_schema(&[
                "markupSource",
                "markupPreview",
                "codeSource",
                "codeOutput",
            ])),
            scope: "window".into(),
            ..Default::default()
        }, Preference {
            key: "notebook.displayOrder".into(),
            title: "Notebook · Display Order".into(),
            help: "Which form of an output to show if it has several, such as text/plain. The first ones are preferred.".into(),
            default: json!([]),
            kind: "array".into(),
            collection: Some(Box::new(host::PreferenceCollection {
                entry: Some(Preference {
                    kind: "string".into(),
                    ..Default::default()
                }),
                ..Default::default()
            })),
            scope: "window".into(),
            ..Default::default()
        }])
}
