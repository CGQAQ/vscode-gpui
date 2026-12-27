//! All names that conditions of shortcuts can ask for.
use super::*;
use std::collections::BTreeMap;

const NAMES: &str = "\
    LinkedEditingInputVisible acceptSuggestionOnEnter activeEditor \
    activeEditorCanToggleReadonly activeEditorGroupEmpty activeEditorGroupIndex \
    activeEditorGroupLast activeEditorGroupLocked activeEditorIsDirty \
    activeEditorIsFirstInGroup activeEditorIsLastInGroup activeEditorIsNotPreview \
    activeEditorIsPinned activeEditorIsReadonly activeEditorIsUntitled activeLogOutput.level \
    cursorAtInlineEdit inlineEditIsVisible inlineSuggestionAlternativeActionVisible \
    tabShouldAcceptInlineEdit tabShouldJumpToInlineEdit \
    activeNamedLayout atEndOfWord auxiliaryBarMaximized breakpointItemType browserStorageScope callStackItemType \
    cancellableOperation notebookCursorNavigationMode \
    cursorAtEndOfQuickInputBox debugState dropWidgetVisible \
    editorColumnSelection editorFocus editorHasMultipleSelections editorHasSelection \
    editorHoverFocused editorHoverVisible editorIsOpen editorLangId \
    editorPartMaximizedEditorGroup editorPartMultipleEditorGroups editorReadonly \
    editorTabMovesFocus editorTextFocus emptyEditorHintVisible explorerViewletFocus \
    extensionHostProfileRecorded isExtensionBisectActive isIssueTroubleshootActive \
    profileSessionState filesExplorerFocus focusedView hasNamedLayouts hasNextTabstop hasPrevTabstop hasOtherSuggestions hasSnippetCompletions \
    inCommandsPicker inDebugMode inDebugRepl inEditorsPicker inFileSymbolsPicker \
    inFilesPicker inLaunchConfigurationsPicker inQuickInput inQuickOpen inRecentFilesPicker \
    inSearchEditor inSnippetChoice inSnippetMode inTasksPicker inTerminalPicker inTerminalsPicker \
    inTextSearchPicker inViewsPicker inWorkspaceSymbolsPicker inZenMode \
    inlineCompletions.snoozed inputFocus interactiveInputCursorAtBoundary \
    interactiveWindowOpen isCenteredLayout isCompositeNotebook isInDiffEditor isInDiffLeftEditor \
    isInDiffRightEditor isLinux isMac isReadingLineWithInlayHints isWindows loadedScriptsItemType localHistoryItemSelectedForCompare mainEditorAreaVisible majorMinorUpdateAvailable mergeEditorLayout \
    mostRecentReplEditor multiCursorModifier multipleEditorGroups notebookCellEditable notebookCellEditorFocused \
    notebookCellExecuting notebookCellExecutionState notebookCellFocused \
    notebookCellHasErrorDiagnostics \
    notebookCellHasOutputs notebookCellInputIsCollapsed notebookCellLineNumbers \
    notebookCellListFocused notebookCellMarkdownEditMode notebookCellOutputIsCollapsed \
    notebookCellToolbarLocation notebookCellType notebookEditable notebookEditorCursorAtBoundary \
    notebookEditorCursorAtLineBoundary notebookEditorFocused notebookHasOutputs \
    notebookLastCellFailed notebookUseConsolidatedOutputButton \
    notebookHasRunningCell notebookHasSomethingRunning notebookInterruptibleKernel \
    kernelHasVariableProvider notebookKernelCount notebookKernelSelected \
    notebookKernelSourceCount notebookMissingKernelExtension notebookMultiSelectCursorState isNotebookMultiSelect notebookType notebookVariableViewEnabled panelAlignment panelFocus panelMaximized \
    panelPosition panelVisible pasteWidgetVisible problemsViewMode \
    quickDiffDecorationCount quickInputAlignment \
    quickInputType resourceExtname resourceLangId resourceScheme \
    saveConflictResolutionContext scm.providerCount scmRepositoryCount scmRepositorySortKey \
    scmRepositoryVisibleCount scmRepositorySelectionMode scmViewIsAnyRepositoryCollapsible \
    scmViewAreAllRepositoriesCollapsed \
    searchInputBoxFocus selectionAnchorSet sideBarVisible stepBackSupported \
    suggestWidgetDetailsFocused suggestWidgetDetailsVisible \
    suggestWidgetHasFocusedSuggestion suggestWidgetMultipleSuggestions suggestWidgetVisible \
    suggestionCanResolve suggestionHasInsertAndReplaceRange suggestionInsertMode \
    suggestionMakesTextEdit terminalEditorActive terminalEditorFocus terminalFocus \
    testing.hasAnyResults testing.isContinuousModeOn testing.isPeekVisible \
    testing.supportsContinuousRun textInputFocus timelineCanCompareSelection updateState \
    git.timeline.selectedForCompare \
    variablesFocused watchExpressionsFocused watchItemType accessibleViewCurrentProviderId \
    activeWebviewPanelId activeCustomEditorId webviewFindWidgetEnabled \
    webviewFindWidgetVisible webviewFindWidgetFocused editorWordWrap canToggleWordWrap \
    isWindowAlwaysOnTop issueReporterOpen focusedSessionIsAttach terminateThreadsSupported \
    stepIntoTargetsSupported hasProfiles isCurrentProfileTransient \
    notebookFindWidgetFocused notebookOutputFocused";

impl Keys {
    /// The value of every name, as extensions write them.
    pub(in crate::workbench) fn all(&self) -> BTreeMap<&str, String> {
        let names = (NAMES.split_whitespace())
            .chain(self.navigation.iter().map(|(name, _)| *name))
            .chain(self.facts.iter().map(|(name, _)| *name))
            .chain(self.parts.iter().map(|(name, _)| *name))
            .chain(self.change_list.iter().map(|(name, _)| *name))
            .chain(self.offers.iter().map(|(name, _)| *name))
            .chain(self.ports.iter().map(|(name, _)| *name))
            .chain(self.terminals.all().iter().map(|(name, _)| *name));
        names
            .filter_map(|name| Some((name, self.get(name)?.replace("_dot_", "."))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names before the arrows of the first `match key` with flags.
    fn asked(source: &str) -> Vec<&str> {
        let (_, rest) = source.split_once("let yes = match key {").unwrap();
        let ends = ["_ => return None", "_ => {\n"];
        let end = ends.iter().filter_map(|end| rest.find(end)).min();
        let arms = &rest[..end.unwrap()];
        (arms.lines())
            .filter(|line| line.starts_with("            \""))
            .map(|line| line.split("=>").next().unwrap())
            .map(|line| line.split(" if ").next().unwrap())
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .filter(|name| !matches!(*name, "true" | "false"))
            .collect()
    }

    #[test]
    fn the_list_has_every_name_that_conditions_can_ask_for() {
        let names: Vec<_> = NAMES.split_whitespace().collect();
        for source in [
            include_str!("../user.rs"),
            include_str!("../../quick_access/keys.rs"),
            include_str!("../../completions/keys.rs"),
            include_str!("../../hovers/keys.rs"),
            include_str!("../../notebook/context.rs"),
        ] {
            let asked = asked(source);
            assert!(asked.len() > 1);
            for name in asked {
                assert!(names.contains(&name), "Add {name} to NAMES.");
            }
        }
    }

    #[test]
    fn values_have_the_dots_of_extensions() {
        let keys = Keys {
            lang: Some("a_dot_b".into()),
            navigation: vec![("canNavigateBack", true)],
            ..Default::default()
        };
        let all = keys.all();
        assert_eq!(all["editorLangId"], "a.b");
        assert_eq!(all["canNavigateBack"], "true");
        assert_eq!(all["editorTextFocus"], "true");
        assert!(!all.contains_key("activeLogOutput.level"));
    }
}
