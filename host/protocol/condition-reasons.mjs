// Names in conditions that this app leaves out on purpose.
export const conditionReasons = [
  { why: 'They belong to the window for agents, which has a layout of its own.', names: [
    'layoutMode', 'sessionsIsPhoneLayout', 'splitLayout', 'terminalsPosition', 'terminalsVisible', 'workbenchScope', 'sessionsDiffViewMode',
  ] },
  { why: 'They belong to services of Microsoft or to the policies of a company.', names: [
    'defaultAccountStatus', 'managedSettingsUpdateRequired', 'remoteTunnelConnection', 'remoteTunnelHasLink', 'embedderIdentifier',
  ] },
  { why: 'An AI search finds them.', names: ['aiResultsRequested', 'aiResultsTitle', 'aiSettingResultsAvailable', 'hasAIResultProviderKey'] },
  { why: 'They are about experiments of VS Code and its own news.', names: ['isRunningUnificationExperiment', 'markdownEditorNudgeOutdated'] },
  { why: 'VS Code takes pictures of its window for reports. The app has no such tool.', names: ['screenshotToolActive'] },
  { why: 'Only the marketplace of VS Code tells what it can sort and filter, and which repositories are signed.', names: [
    'galleryAllPrivateRepositorySigned', 'galleryAllPublicRepositorySigned', 'galleryFilterCapabilities', 'gallerySortCapabilities', 'showPreReleaseVersion',
  ] },
  { why: 'A file in a list of changes has no button that shows all of its lines.', names: ['multiDiffEditorItemAllUnchangedRegionsShown'] },
  { why: 'No language can compare the structure of files yet, also in VS Code.', names: ['scmViewHasStructuralDiffProvider', 'scmViewShowStructuralDiff'] },
  { why: 'Remote windows have them.', names: [
    'selectedRemoteInExplorer', 'openPreviewEnabled', 'tunnelPrivacy', 'tunnelPrivacyEnabled', 'protocolChangable',
  ] },
  { why: 'They are about one row of a view or one cell. Only its own menu and its buttons ask for them, no shortcut of VS Code.', names: [
    'breakWhenValueIsAccessedSupported', 'breakWhenValueIsReadSupported', 'debugSetExpressionSupported', 'debugSetVariableSupported',
    'customTreeView', 'viewContainer', 'viewContainerLocation', 'viewLocation', 'hasHiddenOutputs', 'notebook.diffEditor.*',
    'notebookCellFoldingState', 'notebookCellHasChildren', 'notebookCellHasHeader', 'notebookCellIsFirstOutput', 'notebookCellKind',
    'notebookCellOutputMimeType', 'notebookOutlineElementTarget', 'originalResource', 'originalResourceScheme', 'peekItemType',
    'terminalSplitTerminal', 'terminalTabsMouse', 'testMessage', 'testResultOutdated', 'testResultState', 'testing.isParentRunningContinuously',
    'testing.peekHasStack', 'testing.profile.context.group', 'testing.testItemHasUri', 'testing.testItemIsHidden',
    'portChangable', 'tunnelProtocol', 'tunnelType', 'tunnelViewSelection',
  ] },
  { why: 'VS Code writes its name with a space at the end, so no condition can ask for it.', names: ['extensionResultListFocused'] },
  { why: 'Nothing is on the page that VS Code made it for.', names: ['inPreferencesSearch'] },
  { why: 'What VS Code writes beside the cursor for a moment is a notification here.', names: ['messageVisible'] },
  { why: 'The web view of the system doesn\'t tell whether its developer tools are open.', names: ['browserDevToolsOpen'] },
  { why: 'Only a proposed part of the API for extensions sets it.', names: ['inlineSuggestionSuppressSuggestions'] },
  { why: 'The page of the outputs keeps the keys that are typed into its fields.', names: ['notebookOutputInputFocused'] },
  { why: 'The walkthrough about notebooks is in the list from the start.', names: ['userHasOpenedNotebook'] },
  { why: 'The log of an extension has no filter for its categories.', names: ['output.filter.categories'] },
  { why: 'The files with tasks are read when somebody asks for a task.', names: ['tasksAvailable'] },
  { why: 'The icons of profiles are in a list like all others.', names: ['iconSelectBox*'] },
  { why: 'The editor of the library doesn\'t tell whether there is a step to undo or to redo. The commands do nothing then.', names: ['canRedo', 'canUndo'] },
];
