//! All built-in and contributed keys in the form of keybindings.json.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::LazyLock,
};

/// Commands that are known by another name in VS Code.
const NAMES: &str = "\
    workbench.action.showCommands workbench.action.quickOpen workbench.action.openRecent \
    workbench.action.clearRecentFiles workbench.action.gotoSymbol \
    workbench.action.showAllSymbols workbench.action.splitEditor \
    workbench.action.splitEditorDown workbench.action.toggleEditorGroupLayout \
    workbench.action.joinAllGroups workbench.action.navigateEditorGroups \
    workbench.action.pinEditor workbench.action.keepEditor workbench.action.unpinEditor \
    workbench.action.closeUnmodifiedEditors workbench.action.files.save \
    workbench.action.files.saveAll workbench.action.closeActiveEditor \
    workbench.action.reopenClosedEditor workbench.action.findInFiles \
    workbench.action.replaceInFiles search.action.cancel workbench.action.terminal.new \
    workbench.action.terminal.newWithProfile workbench.action.terminal.toggleTerminal \
    workbench.action.toggleSidebarVisibility editor.action.smartSelect.expand \
    editor.action.smartSelect.shrink editor.action.wordHighlight.next \
    editor.action.wordHighlight.prev editor.action.wordHighlight.trigger \
    editor.action.triggerSuggest editor.action.inlineSuggest.trigger \
    editor.action.triggerParameterHints editor.action.pasteAs editor.action.pasteAsText \
    editor.action.formatDocument editor.action.formatSelection editor.action.formatChanges \
    editor.action.showHover editor.debug.action.showDebugHover \
    editor.action.revealDefinition editor.action.goToReferences editor.action.rename \
    editor.action.quickFix workbench.action.openSettings workbench.action.openSettingsJson \
    workbench.action.openWorkspaceSettingsFile workbench.action.openGlobalKeybindingsFile \
    workbench.action.files.newUntitledFile workbench.action.files.openFile \
    workbench.action.files.openFolder workbench.action.openWorkspace \
    workbench.action.addRootFolder workbench.action.saveWorkspaceAs \
    workbench.action.files.saveAs workbench.action.files.revert \
    workbench.action.toggleAutoSave workbench.files.action.compareWithSaved \
    workbench.action.selectTheme workbench.action.toggleAuxiliaryBar \
    workbench.action.togglePanel workbench.action.nextEditor workbench.action.previousEditor \
    workbench.action.navigateBack workbench.action.navigateForward workbench.action.gotoLine \
    workbench.view.explorer explorer.newFile explorer.newFolder \
    workbench.files.action.collapseExplorerFolders \
    workbench.files.action.refreshFilesExplorer filesExplorer.cut filesExplorer.copy \
    filesExplorer.paste filesExplorer.cancelCut renameFile moveFileToTrash deleteFile \
    workbench.view.scm workbench.view.extensions workbench.view.debug \
    workbench.action.debug.selectDebugConsole workbench.action.debug.nextConsole \
    workbench.action.debug.prevConsole workbench.debug.action.focusRepl \
    workbench.debug.action.toggleRepl workbench.debug.panel.action.clearReplAction \
    repl.action.copyAll workbench.action.tasks.runTask workbench.action.tasks.reRunTask \
    workbench.action.tasks.restartTask workbench.action.tasks.rerunAllRunningTasks \
    workbench.action.tasks.showTasks workbench.action.tasks.build \
    workbench.action.tasks.test workbench.action.tasks.terminate \
    workbench.action.debug.start workbench.action.debug.selectDebugSession \
    workbench.action.debug.continue workbench.action.debug.run \
    workbench.debug.viewlet.action.addWatchExpression \
    workbench.debug.viewlet.action.removeAllWatchExpressions workbench.action.debug.stop \
    workbench.action.debug.showLoadedScripts workbench.action.debug.pause \
    workbench.action.debug.stepOver workbench.action.debug.stepInto \
    workbench.action.debug.stepOut workbench.action.debug.stepBack \
    workbench.action.debug.reverseContinue workbench.action.debug.stepIntoTarget \
    editor.debug.action.runToCursor workbench.action.debug.restartFrame \
    workbench.action.debug.callStackTop workbench.action.debug.callStackBottom \
    workbench.action.debug.callStackUp workbench.action.debug.callStackDown \
    editor.debug.action.toggleBreakpoint \
    workbench.debug.viewlet.action.addFunctionBreakpointAction editor.action.toggleWordWrap \
    editor.action.revealDeclaration editor.action.goToTypeDefinition \
    editor.action.goToImplementation workbench.action.editor.changeLanguageMode \
    workbench.actions.view.problems workbench.action.output.toggleOutput";

/// Keys as VS Code writes them, with Ctrl, Shift, Alt and Cmd in this order.
pub(super) fn json_keys(strokes: &[KeybindingKeystroke], os: OperatingSystem) -> String {
    let ordered = |text: &str| {
        let mut held = vec![];
        let mut key = text;
        while let Some((name, rest)) = key.split_once('+').filter(|(_, rest)| !rest.is_empty()) {
            held.push(name);
            key = rest;
        }
        held.sort_by_key(|name| {
            ["ctrl", "shift", "alt"]
                .iter()
                .position(|m| m == name)
                .unwrap_or(3)
        });
        held.push(key);
        held.join("+")
    };
    let text = key_text(strokes, os);
    text.split(' ').map(ordered).collect::<Vec<_>>().join(" ")
}

fn padded(key: &str) -> String {
    format!("{:<24}", json!(key).to_string() + ",")
}

/// The name of a native command in VS Code.
pub(in crate::workbench) fn known_name(id: &str) -> &str {
    static ALL: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
        (NAMES.split_whitespace())
            .filter_map(|name| Some((alias(name)?, name)))
            .collect()
    });
    ALL.get(id).copied().unwrap_or(id)
}

fn document(rows: &[Row], os: OperatingSystem) -> String {
    let name = |id: &str| known_name(id).to_owned();
    let indent = " ".repeat(37);
    let mut keys = vec![];
    let mut bound = BTreeSet::new();
    for row in rows.iter().filter(|row| !row.strokes.is_empty()) {
        let id = name(&row.id);
        let mut line = format!(
            "{{ \"key\": {} \"command\": {}",
            padded(&json_keys(&row.strokes, os)),
            json!(id)
        );
        if !row.when.is_empty() {
            line += &format!(",\n{indent}\"when\": {}", json!(row.when));
        }
        if let Some(args) = &row.args {
            line += &format!(",\n{indent}\"args\": {args}");
        }
        keys.push(line + " }");
        bound.insert(id);
    }
    let others: BTreeSet<_> = (rows.iter())
        .map(|row| name(&row.id))
        .filter(|id| !bound.contains(id) && !id.starts_with('_') && !id.starts_with("vscode."))
        .collect();
    let others: Vec<_> = others.into_iter().collect();
    format!(
        "// Override key bindings by placing them into your key bindings file.\n[\n{}\n]\n\n\
         // Here are other available commands: \n// - {}",
        keys.join(",\n"),
        others.join("\n// - ")
    )
}

impl Workbench {
    pub(in crate::workbench) fn default_shortcuts(&self, cx: &App) -> String {
        let os = cx.platform_info().os;
        document(&catalog(self, None, os), os)
    }

    /// Every command that a shortcut can have, with its title.
    pub(in crate::workbench) fn command_names(&self, cx: &App) -> BTreeMap<String, String> {
        let name = |id: &str| known_name(id).to_owned();
        let rows = catalog(self, None, cx.platform_info().os);
        (rows.into_iter())
            .filter(|row| !row.id.starts_with('_'))
            .map(|row| (name(&row.id), row.title))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_names_belong_to_built_in_commands() {
        let mut seen = std::collections::HashSet::new();
        for name in NAMES.split_whitespace() {
            let id = alias(name).unwrap_or_else(|| panic!("{name}"));
            assert!(id != name && seen.insert(id), "{name}");
        }
    }

    #[test]
    fn modifiers_have_the_order_of_vscode() {
        for (os, keys, text) in [
            (OperatingSystem::Windows, "alt-shift-i", "shift+alt+i"),
            (
                OperatingSystem::Windows,
                "ctrl-k ctrl-alt-shift-down",
                "ctrl+k ctrl+shift+alt+down",
            ),
            (OperatingSystem::Windows, "ctrl-+", "ctrl++"),
            (OperatingSystem::Mac, "cmd-alt-shift-f", "shift+alt+cmd+f"),
        ] {
            let strokes: Vec<_> = (keys.split(' '))
                .map(|key| KeybindingKeystroke::from_keystroke(Keystroke::parse(key).unwrap()))
                .collect();
            assert_eq!(json_keys(&strokes, os), text);
        }
    }

    #[test]
    fn keys_have_the_layout_of_the_default_keys_of_vscode() {
        let os = OperatingSystem::Windows;
        let row = |id: &str, keys: &str| Row {
            id: id.into(),
            title: String::new(),
            source: String::new(),
            strokes: parse_strokes(keys, os).unwrap_or_default(),
            when: String::new(),
            args: None,
            slot: None,
            removed: false,
        };
        let rows = [
            row("settings", "ctrl-,"),
            Row {
                when: "editorTextFocus".into(),
                args: Some(json!({"to": 1})),
                ..row("demo.go", "ctrl-k ctrl-g")
            },
            row("theme", ""),
            row("settings", ""),
            row("_private", ""),
            row("demo.other", ""),
        ];
        let text = document(&rows, os);
        assert_eq!(
            text,
            "// Override key bindings by placing them into your key bindings file.\n[\n\
             { \"key\": \"ctrl+,\",                \"command\": \"workbench.action.openSettings\" },\n\
             { \"key\": \"ctrl+k ctrl+g\",         \"command\": \"demo.go\",\n\
             \x20                                    \"when\": \"editorTextFocus\",\n\
             \x20                                    \"args\": {\"to\":1} }\n]\n\n\
             // Here are other available commands: \n// - demo.other\n// - workbench.action.selectTheme"
        );
    }
}
