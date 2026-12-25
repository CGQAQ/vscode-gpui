//! Settings that only the file can show whole, and what belongs to them.
use super::*;
use crate::workbench::terminals::profiles;

const BLAME: &str = "What the text says. These stand for parts of the commit: ${subject}, ${authorName}, ${authorEmail}, ${authorDate}, ${authorDateAgo}, ${hash}, ${hashShort}.";

pub(super) fn rows() -> Vec<Preference> {
    let mut affinity = exclude_schema();
    affinity.entry = Some(Preference {
        kind: "integer".into(),
        ..Default::default()
    });
    let mut all = vec![
        table(
            "workbench.editorAssociations",
            "Workbench · Editor Associations",
            "Choose the editor for files by their names, such as *.svg and default for the text editor. The second one is the ID of an editor.",
            json!({}),
            text_schema(),
        ),
        table(
            "workbench.diffEditorAssociations",
            "Workbench · Diff Editor Associations",
            "Choose the editor for comparisons of files by their names, such as *.svg and default for the text editor. Without a match, Editor Associations decide.",
            json!({}),
            text_schema(),
        ),
        table(
            "extensions.experimental.affinity",
            "Extensions · Affinity",
            "Run extensions in an extension host of their own. Give each a number, such as 1 for publisher.name. The same number means the same host. This applies after the extension host restarts.",
            json!({}),
            affinity,
        ),
        file(
            "extensions.supportUntrustedWorkspaces",
            "Extensions · Support Untrusted Workspaces",
            "Say yourself whether an extension runs in Restricted Mode, for example { \"publisher.name\": { \"supported\": true, \"version\": \"1.0.0\" } }. \"limited\" and false are possible, too, and without a version it counts for all of them. Only your user settings count. This applies after the extension host restarts.",
            json!({}),
        ),
        file(
            "remote.extensionKind",
            "Remote · Extension Kind",
            "Override the kind of an extension, for example { \"publisher.name\": [\"ui\"] }. \"ui\" extensions run on this computer while \"workspace\" extensions run on the one that has the folder. An extension has to be installed on its side. This applies after the extension host restarts.",
            json!({}),
        ),
        words(
            "workbench.browser.userAgent",
            "Workbench · Browser: User Agent",
            "The name of the browser that browser tabs send to sites. Leave it empty for the usual one. The emulation of a device can replace it.",
            "",
        ),
        file(
            "workbench.colorCustomizations",
            "Workbench · Color Customizations",
            "Other colors for parts of the window, such as { \"statusBar.background\": \"#663399\" }. The name of a theme in brackets, such as \"[Dark 2026]\", holds those for one theme.",
            json!({}),
        ),
        file(
            "editor.tokenColorCustomizations",
            "Editor · Token Color Customizations",
            "Other colors and styles for code, by its kind such as comments, or with textMateRules.",
            json!({}),
        ),
        file(
            "editor.semanticTokenColorCustomizations",
            "Editor · Semantic Token Color Customizations",
            "Other colors and styles for what extensions know about names in code, as rules.",
            json!({}),
        ),
        file(
            "editor.codeActionsOnSave",
            "Editor · Code Actions On Save",
            "What to run when a file is saved, such as { \"source.organizeImports\": \"explicit\" }. With always it also runs when files save themselves, except after a delay.",
            json!({}),
        ),
        file(
            "launch",
            "Launch",
            "Configurations for debugging that are there in every folder. They look like those of launch.json.",
            json!({"configurations": [], "compounds": []}),
        ),
        choice(
            "task.allowAutomaticTasks",
            "Task · Allow Automatic Tasks",
            "Offer the tasks that a folder wants to run when it opens. Each one still waits for your answer. Before you choose a value here, they are offered.",
            &[
                (json!("off"), "Never offer them."),
                (json!("on"), "Always offer them."),
            ],
        ),
        words(
            "git.blame.statusBarItem.template",
            "Git · Blame in Status Bar: Template",
            BLAME,
            "${authorName} (${authorDateAgo})",
        ),
        words(
            "git.blame.editorDecoration.template",
            "Git · Blame in Editor: Template",
            BLAME,
            "${subject}, ${authorName} (${authorDateAgo})",
        ),
        switch(
            "git.blame.editorDecoration.disableHover",
            "Git · Blame in Editor: Disable Hover",
            "Show nothing more when the pointer rests on the text at the end of the line.",
            false,
        ),
    ];
    // Windows of other computers use those of their system.
    for (system, name) in [("windows", "Windows"), ("osx", "macOS"), ("linux", "Linux")] {
        for (group, title, help) in [
            (
                "profiles",
                "Profiles",
                "The shells of the list for new terminals, with a path, args and env. User settings only.",
            ),
            (
                "env",
                "Environment",
                "Variables for all new terminals. A null value removes a variable. User settings only.",
            ),
        ] {
            let key = format!("terminal.integrated.{group}.{system}");
            if key != profiles::key(group) {
                let title = format!("Terminal · {title}: {name}");
                let help = format!("For folders on a computer with {name}. {help}");
                let mut row = file(&key, &title, &help, json!({}));
                row.scope = "machine".into();
                all.push(row);
            }
        }
        let key = format!("terminal.integrated.defaultProfile.{system}");
        if key != profiles::key("defaultProfile") {
            let title = format!("Terminal · Default Profile: {name}");
            let help = format!(
                "The name of the shell for new terminals of folders on a computer with {name}. User settings only."
            );
            let mut row = words(&key, &title, &help, "");
            row.default = Value::Null;
            row.scope = "machine".into();
            all.push(row);
        }
    }
    all
}
