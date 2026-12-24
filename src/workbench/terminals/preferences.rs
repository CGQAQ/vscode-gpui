//! Terminal settings that are a text, a color or a list.
use super::{commands::COLORS, file_commands::external::Shell, *};
use crate::{
    host::Preference,
    terminal::{IGNORED, SCHEMES},
    workbench::settings::collection,
};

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
        (
            "terminal.integrated.tabs.title",
            "Terminal · Tabs: Title",
            "The names of terminals. These variables work: ${process}, ${sequence} for the title that a program sets, ${cwd}, ${cwdFolder}, ${workspaceFolder}, ${workspaceFolderName}, ${task}, ${shellType}, ${shellCommand} and ${separator}.",
            json!(label::TITLE),
            None,
        ),
        (
            "terminal.integrated.tabs.description",
            "Terminal · Tabs: Description",
            "The text behind the names of terminals, with the same variables.",
            json!(label::DETAIL),
            None,
        ),
        (
            "terminal.integrated.tabs.separator",
            "Terminal · Tabs: Separator",
            "What ${separator} puts between two variables that are not empty.",
            json!(label::SEPARATOR),
            None,
        ),
        (
            "terminal.integrated.tabs.defaultIcon",
            "Terminal · Tabs: Default Icon",
            "The name of the icon for terminals without one of their own.",
            json!("terminal"),
            None,
        ),
        (
            Shell::SETTING,
            if cfg!(windows) {
                "Terminal · External: Windows Exec"
            } else if cfg!(target_os = "macos") {
                "Terminal · External: Osx Exec"
            } else {
                "Terminal · External: Linux Exec"
            },
            if cfg!(windows) {
                "The program that opens as an external terminal, such as wt.exe for Windows Terminal."
            } else if cfg!(target_os = "macos") {
                "The app that opens as an external terminal, such as iTerm.app."
            } else {
                "The program that opens as an external terminal, such as konsole."
            },
            json!(Shell::new(None).program),
            None,
        ),
    ]);
    let texts = texts.map(|mut row| {
        if row.key == "terminal.integrated.cwd" {
            row.scope = "resource".into();
        } else if row.key == Shell::SETTING {
            row.scope = "application".into();
        }
        row
    });
    let colors = COLORS.map(|color| json!(format!("terminal.ansi{color}")));
    let color = Preference {
        key: "terminal.integrated.tabs.defaultColor".into(),
        title: "Terminal · Tabs: Default Color".into(),
        help: "The color of the icons of terminals without one of their own.".into(),
        kind: "string".into(),
        scope: "window".into(),
        choices: std::iter::once(Value::Null).chain(colors).collect(),
        ..Default::default()
    };
    let object = |key: &str, title: &str, help: &str, default, collection| Preference {
        key: format!("terminal.integrated.suggest.{key}"),
        title: format!("Terminal · Suggest: {title}"),
        help: help.into(),
        kind: "object".into(),
        scope: "window".into(),
        default,
        collection: Some(collection),
        ..Default::default()
    };
    texts.chain([
        color,
        object(
            "quickSuggestions",
            "Quick Suggestions",
            "Open the suggestions while you type: for commands, which are the first word of a line, or for arguments, which are the rest.",
            json!({ "commands": "off", "arguments": "off", "unknown": "off" }),
            collection::choice_schema(&["commands", "arguments"], &["on", "off"]),
        ),
        object(
            "providers",
            "Providers",
            "Extensions by their ID, such as vscode.terminal-suggest. One with false suggests nothing in terminals.",
            json!({}),
            collection::exclude_schema(),
        ),
        object(
            "windowsExecutableExtensions",
            "Windows Executable Extensions",
            "Ends of file names, such as .rb, that count as programs on Windows. Set a usual one to false to leave it out.",
            json!({}),
            collection::exclude_schema(),
        ),
        list(
            "terminal.integrated.stickyScroll.ignoredCommands",
            "Terminal · Sticky Scroll: Ignored Commands",
            "Commands that never stay at the top of a terminal. Write the whole command.",
            &IGNORED,
        ),
        Preference {
            key: "terminal.integrated.autoReplies".into(),
            title: "Terminal · Auto Replies".into(),
            help: "Text of programs, and what to type when it appears, such as \"Terminate batch job (Y/N)\" and \"Y\\r\". The \\r is Enter. Use null to turn one off.".into(),
            kind: "object".into(),
            scope: "window".into(),
            default: json!({}),
            collection: Some(collection::text_schema()),
            ..Default::default()
        },
        list(
            "terminal.integrated.allowedLinkSchemes",
            "Terminal · Allowed Link Schemes",
            "What links of programs in a terminal can begin with, such as https. For all others there is a question first.",
            &SCHEMES,
        ),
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
        assert_eq!(row("tabs.title").default, "${process}");
        let color = row("tabs.defaultColor");
        assert_eq!((color.choices.len(), &color.default), (9, &Value::Null));
        assert_eq!(color.choices[2], "terminal.ansiRed");
        let quick = row("suggest.quickSuggestions");
        let fields = &quick.collection.as_ref().unwrap().fields;
        assert_eq!(fields.len(), 2);
        for field in fields {
            assert!(field.choices.contains(&quick.default[&field.key]));
        }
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
