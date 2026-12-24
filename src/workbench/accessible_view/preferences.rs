//! The rows of the view in the Settings editor.
use super::*;
use host::Preference;

/// Each hint for a screen reader with the end of its key.
const HINTS: [(&str, &str, &str); 16] = [
    (
        "terminal",
        "Terminal",
        "that there is help for the terminal when you go to it",
    ),
    (
        "diffEditor",
        "Comparison",
        "that there is help for a comparison when you go to it",
    ),
    (
        "diffEditorActive",
        "Comparison in Front",
        "that the editor in front is a comparison",
    ),
    (
        "inlineCompletions",
        "Inline Suggestion",
        "how to read an inline suggestion as a text",
    ),
    (
        "keybindingsEditor",
        "Keyboard Shortcuts",
        "that there is help for the page with the keyboard shortcuts when you go to it",
    ),
    (
        "notebook",
        "Notebook",
        "that there is help for a notebook when you go to it",
    ),
    (
        "replEditor",
        "REPL",
        "that there is help for a REPL or an interactive window when you go to it",
    ),
    (
        "walkthrough",
        "Walkthrough",
        "how to read a walkthrough as a text",
    ),
    ("hover", "Hover", "how to read a hover as a text"),
    (
        "notification",
        "Notification",
        "how to read a notification as a text",
    ),
    (
        "comments",
        "Comments",
        "that there is help for comments when you go to one",
    ),
    (
        "debug",
        "Debugging",
        "that there is help for the debug console and the Run and Debug view when you go to them",
    ),
    (
        "sourceControl",
        "Source Control",
        "that there is help for Source Control when you go to it",
    ),
    (
        "multiDiffEditorFileList",
        "Changed Files",
        "that there is help for the list beside the changes of several files when you go to it",
    ),
    (
        "find",
        "Find",
        "that there is help for Find and for Search when you go to them",
    ),
    (
        "emptyEditorHint",
        "Empty Editor",
        "what you can do in an empty editor",
    ),
];

fn row(key: &str, title: &str, help: &str, default: Value) -> Preference {
    Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "native".into(),
        scope: "window".into(),
        choices: match default == true {
            true => vec![json!(true), json!(false)],
            false => vec![json!(false), json!(true)],
        },
        default,
        ..Default::default()
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let hints = HINTS.iter().map(|(name, title, when)| {
        row(
            &format!("accessibility.verbosity.{name}"),
            &format!("Accessibility · Hints · {title}"),
            &format!("Let a screen reader say {when}."),
            json!(true),
        )
    });
    let others = [
        row(
            CLOSE_ON_KEY,
            "Accessibility · Accessible View · Close on Key Press",
            "Close the Accessible View when you type a letter, a digit or a sign.",
            json!(true),
        ),
        row(
            HIDDEN,
            "Accessibility · Hide Accessible View",
            "Keep the Accessible View and the help out of sight. A screen reader still reads them.",
            json!(false),
        ),
        row(
            "terminal.integrated.accessibleViewFocusOnCommandExecution",
            "Terminal · Accessible View Focus On Command Execution",
            "Go to the output of the terminal in the Accessible View when a command runs. Needs shell integration.",
            json!(false),
        ),
        Preference {
            choices: vec![json!(false), json!(true), json!("always")],
            ..row(
                "terminal.integrated.accessibleViewPreserveCursorPosition",
                "Terminal · Accessible View Preserve Cursor Position",
                "Come back to the line where you were in the output of a terminal: never, until there is new output (true), or always.",
                json!(false),
            )
        },
        Preference {
            scope: "language-overridable".into(),
            ..row(
                "editor.screenReaderAnnounceInlineSuggestion",
                "Editor · Screen Reader Announce Inline Suggestion",
                "Let a screen reader say an inline suggestion.",
                json!(true),
            )
        },
    ];
    hints.chain(others)
}

#[test]
fn every_topic_has_a_row_for_its_hints() {
    let keys: Vec<_> = preferences().map(|row| row.key).collect();
    for topic in [
        Topic::Diff,
        Topic::Notebook,
        Topic::Repl,
        Topic::Terminal,
        Topic::Console,
        Topic::Debug,
        Topic::Comments,
        Topic::Changes,
        Topic::Files,
        Topic::Search,
        Topic::Find,
        Topic::Shortcuts,
        Topic::Walkthrough,
        Topic::Hover,
        Topic::Suggestion,
        Topic::Notification,
    ] {
        let key = topic.verbosity().unwrap();
        assert!(keys.iter().any(|row| row == key), "{key}");
    }
}
