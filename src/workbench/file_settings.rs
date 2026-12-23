//! Settings for files whose values are lists or typed, or belong to the
//! computer.
use super::*;
use host::Preference;
use serde_json::Map;

const HOME: &str = "files.dialog.defaultPath";

/// Paths below a workspace folder that are not watched for changes.
pub(super) fn unwatched() -> Value {
    let mut patterns = Map::new();
    for start in ["", "*/"] {
        for folder in [".git/objects", ".git/subtree-cache", ".hg/store"] {
            patterns.insert(format!("{start}{folder}/**"), json!(true));
        }
    }
    patterns.into()
}

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    let typed = fonts::typed(vec![
        (
            "workbench.editor.defaultBinaryEditor",
            "Workbench · Editor: Default Binary Editor",
            "The editor for files that are not text, by its ID. Use default for the text editor. Leave it empty to choose each time.",
            json!(""),
            None,
        ),
        (
            HOME,
            "Files · Dialog: Default Path",
            "The folder where file dialogs start when no file or folder is open. Use an absolute path.",
            json!(""),
            None,
        ),
    ])
    .map(|mut row| {
        if row.key == HOME {
            row.scope = "machine".into();
        }
        row
    });
    let text = || Preference {
        kind: "string".into(),
        ..Default::default()
    };
    typed.chain([
        Preference {
            key: "files.watcherExclude".into(),
            title: "Files · Watcher Exclude".into(),
            help: "Paths and patterns whose changes on disk are not noticed. Add large folders with build results to save time. Relative ones start at the workspace folder.".into(),
            default: unwatched(),
            kind: "object".into(),
            collection: Some(settings::collection::exclude_schema()),
            scope: "resource".into(),
            ..Default::default()
        },
        Preference {
            key: "files.watcherInclude".into(),
            title: "Files · Watcher Include".into(),
            help: "Linked folders inside the workspace whose changes are noticed too. Extensions then hear about them.".into(),
            default: json!([]),
            kind: "array".into(),
            collection: Some(Box::new(host::PreferenceCollection {
                entry: Some(text()),
                ..Default::default()
            })),
            scope: "resource".into(),
            ..Default::default()
        },
    ])
}
