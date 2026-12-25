//! The font settings in the Settings editor. Families and sizes can be typed.
use super::*;
use host::Preference;

/// The key, a title, help, the usual value and its limits. Without limits it
/// is text.
pub(in crate::workbench) type Row = (
    &'static str,
    &'static str,
    &'static str,
    Value,
    Option<(f64, f64)>,
);

/// The families that are used without a setting.
pub(super) fn usual() -> String {
    DEFAULT
        .iter()
        .map(|name| match name.contains(' ') {
            true => format!("'{name}'"),
            false => (*name).to_owned(),
        })
        .chain((!DEFAULT.contains(&"monospace")).then(|| "monospace".to_owned()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn rows() -> Vec<Row> {
    let size = Some((0., 100.));
    vec![
        (
            "editor.fontFamily",
            "Editor · Font Family",
            "Fonts separated by commas. The first one that is installed is used, and the others fill in characters it lacks.",
            json!(usual()),
            None,
        ),
        (
            "editor.codeLensFontFamily",
            "Editor · Code Lens Font Family",
            "Font of the links above code. Leave it empty for that of the window.",
            json!(""),
            None,
        ),
        (
            "editor.codeLensFontSize",
            "Editor · Code Lens Font Size",
            "Size of the links above code in pixels. With 0 it is 90% of the editor's.",
            json!(0),
            size,
        ),
        (
            "editor.inlayHints.fontFamily",
            "Editor · Inlay Hints: Font Family",
            "Font of inlay hints. Leave it empty for that of the editor.",
            json!(""),
            None,
        ),
        (
            "editor.inlayHints.fontSize",
            "Editor · Inlay Hints: Font Size",
            "Size of inlay hints in pixels. With 0, below 5 and above the size of the editor it is that one.",
            json!(0),
            size,
        ),
        (
            "editor.inlineSuggest.fontFamily",
            "Editor · Inline Suggest: Font Family",
            "Font of the grey text that extensions suggest at the cursor. With default it is that of the editor.",
            json!("default"),
            None,
        ),
        (
            "terminal.integrated.fontFamily",
            "Terminal · Font Family",
            "Font of terminals. Leave it empty for that of the editor.",
            json!(""),
            None,
        ),
        (
            "terminal.integrated.fontSize",
            "Terminal · Font Size",
            "Text size in terminals in pixels.",
            json!(13),
            Some((6., 100.)),
        ),
        (
            "terminal.integrated.lineHeight",
            "Terminal · Line Height",
            "Height of a row, as a multiple of the font's height.",
            json!(1),
            Some((1., 10.)),
        ),
        (
            "debug.console.fontFamily",
            "Debug · Console Font Family",
            "Font of the Debug Console. With default it is that of the editor.",
            json!("default"),
            None,
        ),
        (
            "debug.console.fontSize",
            "Debug · Console Font Size",
            "Text size in the Debug Console in pixels.",
            json!(12),
            Some((1., 100.)),
        ),
        (
            "debug.console.lineHeight",
            "Debug · Console Line Height",
            "Row height in the Debug Console in pixels. With 0 it follows the font size.",
            json!(0),
            size,
        ),
        (
            "notebook.output.fontFamily",
            "Notebook · Output Font Family",
            "Font of text that a cell prints. Leave it empty for that of the editor.",
            json!(""),
            None,
        ),
        (
            "notebook.output.fontSize",
            "Notebook · Output Font Size",
            "Size of text that a cell prints in pixels. With 0 it is that of the editor.",
            json!(0),
            size,
        ),
        (
            "notebook.output.lineHeight",
            "Notebook · Output Line Height",
            "Use 0 for that of the editor, a multiplier below 9, or a height in pixels.",
            json!(0),
            size,
        ),
        (
            "notebook.markup.fontFamily",
            "Notebook · Markup Font Family",
            "Font of formatted text in Markdown cells and outputs. Leave it empty for that of the window.",
            json!(""),
            None,
        ),
        (
            "notebook.markup.fontSize",
            "Notebook · Markup Font Size",
            "Size of formatted text in Markdown cells and outputs. With 0 it is 120% of the editor's.",
            json!(0),
            size,
        ),
        (
            "notebook.markdown.lineHeight",
            "Notebook · Markdown Line Height",
            "Row height of formatted text in Markdown cells and outputs. With 0 it follows the font size.",
            json!(0),
            size,
        ),
        (
            "scm.inputFontFamily",
            "Source Control · Input Font Family",
            "Font of commit messages. Use default for that of the window, editor for that of the editor, or a name.",
            json!("default"),
            None,
        ),
        (
            "scm.inputFontSize",
            "Source Control · Input Font Size",
            "Size of commit messages in pixels.",
            json!(13),
            Some((6., 100.)),
        ),
    ]
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    typed(rows())
}

/// Settings for which a text or number is typed.
pub(in crate::workbench) fn typed(rows: Vec<Row>) -> impl Iterator<Item = Preference> {
    rows.into_iter()
        .map(|(key, title, help, default, limits)| Preference {
            key: key.into(),
            title: title.into(),
            help: help.into(),
            default,
            kind: if limits.is_some() { "number" } else { "string" }.into(),
            minimum: limits.map(|(least, _)| least),
            maximum: limits.map(|(_, most)| most),
            scope: if key.starts_with("editor.") {
                "language-overridable"
            } else {
                "window"
            }
            .into(),
            ..Default::default()
        })
}
