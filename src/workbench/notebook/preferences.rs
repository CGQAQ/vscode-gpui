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
            "notebook.confirmDeleteRunningCell",
            "Notebook · Confirm Delete Running Cell",
            "Ask before you delete a cell that runs.",
            on(),
        ),
    ]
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
