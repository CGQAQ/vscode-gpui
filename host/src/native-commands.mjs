// Code OSS workbench commands whose implementation is native. An extension
// runs one through the same action as a shortcut, so prompts still appear.
// Commands that the host itself answers must stay out of this list.
// The Rust native_commands test checks that every ID here has an action.
export const nativeCommands = new Set([
  'workbench.action.showCommands', 'workbench.action.openRecent', 'workbench.action.clearRecentFiles',
  'workbench.action.toggleEditorGroupLayout', 'workbench.action.joinAllGroups',
  'workbench.action.pinEditor', 'workbench.action.unpinEditor', 'workbench.action.keepEditor',
  'workbench.action.closeActiveEditor', 'workbench.action.closeUnmodifiedEditors',
  'workbench.action.nextEditor', 'workbench.action.previousEditor',
  'workbench.action.navigateBack', 'workbench.action.navigateForward', 'workbench.action.gotoLine',
  'workbench.action.findInFiles', 'workbench.action.replaceInFiles',
  'workbench.action.files.newUntitledFile', 'workbench.action.files.openFile', 'workbench.action.files.openFolder',
  'workbench.action.files.saveAs', 'workbench.action.files.revert', 'workbench.action.files.toggleAutoSave',
  'workbench.action.openWorkspace', 'workbench.action.addRootFolder', 'workbench.action.saveWorkspaceAs',
  'workbench.action.openSettings', 'workbench.action.openSettings2', 'workbench.action.openSettingsJson',
  'workbench.action.openWorkspaceSettingsFile', 'workbench.action.openGlobalKeybindings',
  'workbench.action.openGlobalKeybindingsFile', 'workbench.action.selectIconTheme',
  'workbench.action.toggleSidebarVisibility', 'workbench.action.togglePanel',
  'workbench.view.explorer', 'workbench.view.search', 'workbench.view.extensions', 'workbench.view.debug', 'workbench.view.testing',
  'workbench.actions.view.problems', 'workbench.action.editor.changeLanguageMode',
  'workbench.action.terminal.new', 'workbench.action.terminal.toggleTerminal', 'workbench.action.terminal.split',
  'workbench.action.terminal.unsplit', 'workbench.action.terminal.focusNextPane', 'workbench.action.terminal.focusPreviousPane',
  'workbench.action.terminal.kill', 'workbench.action.terminal.killViewOrEditor', 'workbench.action.createTerminalEditorSameGroup',
  'editor.action.showHover', 'editor.action.revealDefinition',
  'editor.action.revealDeclaration', 'editor.action.goToDeclaration', 'editor.action.goToTypeDefinition',
  'editor.action.goToImplementation', 'editor.action.goToReferences', 'editor.action.rename', 'editor.action.quickFix',
  'editor.action.toggleWordWrap', 'editor.action.toggleOvertypeInsertMode', 'editor.debug.action.toggleBreakpoint',
  'workbench.debug.viewlet.action.addWatchExpression', 'workbench.debug.viewlet.action.removeAllWatchExpressions',
  'workbench.debug.viewlet.action.addFunctionBreakpointAction',
  'workbench.action.debug.pause', 'workbench.action.debug.stepOver', 'workbench.action.debug.stepInto',
  'workbench.action.debug.stepOut',
]);
