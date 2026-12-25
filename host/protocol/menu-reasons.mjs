// Entries of menus that differ from VS Code on purpose. A name is a command or
// `>` with a menu, alone or after the menu that has it, or the beginning of
// several commands with a *.
export const menuReasons = [
  { why: 'Only extensions have entries in these menus. They appear with the first one.', names: ['>EditorContextShare', '>EditorContextCopy', '>EditorTitleContextShare', '>ExplorerContextShare', '>EditorTitleRun', '>SCMResourceContextShare'] },
  { why: 'The page has buttons for this, so it is not in the menu of the title.', names: [
    'EditorTitle workbench.action.closeActiveEditor', 'EditorTitle workbench.action.unpinEditor', 'EditorTitle workbench.action.splitEditor', 'EditorTitle workbench.action.lockEditorGroup',
    'EditorTitle workbench.action.unlockEditorGroup', 'EditorTitle workbench.action.createTerminalEditorSameGroup', 'EditorTitle workbench.action.toggleMaximizeEditorGroup',
    'EditorTitle workbench.action.browser.openFile', 'EditorTitle workbench.action.openGlobalKeybindings', 'imagePreview.reopenAsPreview', 'imagePreview.reopenAsText',
    '>NotebookEditorLayoutConfigure', 'EditorTitle workbench.extensions.action.*', '_workbench.openUserSettingsEditor',
    'testing.coverageFilterToTestInEditor', 'testing.toggleInlineCoverage'] },
  { why: 'The message about the conflict has buttons for this.', names: ['workbench.files.action.acceptLocalChanges', 'workbench.files.action.revertLocalChanges'] },
  { why: 'The toolbar shows the list of programs without a command.', names: ['DebugToolBar workbench.action.debug.focusProcess'] },
  { why: 'A cell has a menu of its own, also with a click on its text.', names: ['>NotebookCellTitle'] },
  { why: 'It shows while the window is on another computer. In other windows of VS Code it only closes the folder.', names: ['workbench.action.remote.close'] },
  { why: 'All ports of the app are on this computer, so none can be public.', names: ['>TunnelPrivacy'] },
  { why: 'A button of its own opens the list of sources.', names: ['>TimelineFilterSubMenu'] },
  { why: 'It belongs to the web page that a window of VS Code is.', names: ['workbench.action.toggleDevTools'] },
  { why: 'The symbols in it come from an extension with an unfinished API.', names: ['workbench.scm.action.toggleShowStructuralDiff'] },
  { why: 'It opens the chat.', names: ['workbench.action.askVScode'] },
  { why: 'The app puts its views above the entries, as VS Code does.', names: ['ViewContainerTitle >Views'] },
  { why: 'Run and Debug has buttons of its own in its title.', names: ['ViewContainerTitle workbench.action.debug.*'] },
  { why: 'Only the marketplace of VS Code has featured extensions.', names: ['extensions.filter.featured'] },
  { why: 'The app has no Settings Sync.', names: ['workbench.extensions.action.installAndDonotSync', 'workbench.extensions.action.installPrereleaseAndDonotSync', 'workbench.extensions.action.toggleIgnoreExtension'] },
  { why: 'Only the releases of VS Code know the addresses, so the comparison does not see them.', names: [
    'update.showCurrentReleaseNotes', 'workbench.action.keybindingsReference', 'workbench.action.openDocumentationUrl', 'workbench.action.openRequestFeatureUrl', 'workbench.action.openTipsAndTricksUrl',
    'workbench.action.openVideoTutorialsUrl'] },
];
// Places in `contributes.menus` that the app doesn't have.
export const noPlace = [
  { why: 'GPUI has nothing for the Touch Bar of a Mac.', names: ['touchBar'] },
  { why: 'Only VS Code on the web has this menu.', names: ['menuBar/home'] },
  { why: 'They belong to the chat and to agents.', names: ['chat*', 'agents/*', 'editor/context/chat', 'searchPanel/aiResults/commands'] },
];
export const others = [
  { why: 'It is the list of all commands, which `parity.md` compares.', names: ['CommandPalette'] },
  { why: 'The search field of the view has these as buttons.', names: ['extensionsSearchActionsMenu'] },
  { why: 'They belong to the chat.', names: ['ChatAttachmentsContext', 'ChatImageContext', 'ChatInlineResourceAnchorContext', 'ChatInputResourceAttachmentContext', 'InlineChatEditorAffordance'] },
];
