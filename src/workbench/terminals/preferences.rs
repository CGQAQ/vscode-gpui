//! Terminal settings that are a text or a list.
use super::*;
use crate::{host::Preference, workbench::settings::collection};

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let texts = fonts::typed(vec![
        (
            "terminal.integrated.cwd",
            "Terminal · Cwd",
            "The folder where terminals start. A relative path begins at the workspace folder. Variables such as ${userHome} work.",
            json!(""),
            None,
        ),
        (
            "terminal.integrated.wordSeparators",
            "Terminal · Word Separators",
            "Characters that end a word when you double-click in a terminal.",
            json!(" ()[]{}',\"`─‘’“”|"),
            None,
        ),
    ]);
    let texts = texts.map(|mut row| {
        if row.key == "terminal.integrated.cwd" {
            row.scope = "resource".into();
        }
        row
    });
    texts.chain([
        list(
            "terminal.integrated.commandsToSkipShell",
            "Terminal · Commands To Skip Shell",
            "Commands whose keys work in a terminal. All others go to the shell. Put a minus before a command to give the shell its key.",
            &[],
        ),
        list(
            "terminal.integrated.ignoreProcessNames",
            "Terminal · Ignore Process Names",
            "Programs that count as part of the shell when Code GPUI looks for running ones.",
            &closing::IGNORED,
        ),
    ])
}

fn list(key: &str, title: &str, help: &str, names: &[&str]) -> Preference {
    let mut collection = collection::text_schema();
    collection.unique = true;
    Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "array".into(),
        scope: "window".into(),
        default: json!(names),
        collection: Some(collection),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_and_lists_can_be_edited_as_what_they_are() {
        let rows: Vec<_> = preferences().collect();
        let row = |name: &str| {
            let key = format!("terminal.integrated.{name}");
            rows.iter().find(|row| row.key == key).unwrap()
        };
        assert_eq!(
            (row("cwd").kind.as_str(), row("cwd").scope.as_str()),
            ("string", "resource")
        );
        assert_eq!(row("wordSeparators").kind, "string");
        for name in ["commandsToSkipShell", "ignoreProcessNames"] {
            let row = row(name);
            let entry = row.collection.as_ref().unwrap().entry.as_ref().unwrap();
            assert_eq!(
                (row.kind.as_str(), entry.kind.as_str()),
                ("array", "string")
            );
            assert!(row.default.is_array());
        }
    }
}
