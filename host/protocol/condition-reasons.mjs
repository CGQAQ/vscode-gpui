// Names in conditions that this app leaves out on purpose.
export const conditionReasons = [
  { why: 'Only answers of chats have blocks of code there.', names: ['accessibleViewContainsCodeBlocks', 'accessibleViewInCodeBlock'] },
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
    'remoteConnectionState', 'selectedRemoteInExplorer', 'openPreviewEnabled', 'tunnelPrivacy', 'tunnelPrivacyEnabled', 'protocolChangable',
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
  { why: 'The icons of profiles are in a list like all others.', names: ['iconSelectBox*'] },
  { why: 'The editor of the library doesn\'t tell whether there is a step to undo or to redo. The commands do nothing then.', names: ['canRedo', 'canUndo'] },
];
