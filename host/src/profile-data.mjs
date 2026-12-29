import { dirname, join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { parse } from 'vs/base/common/json.js';
import { applyEdits, setProperty } from 'vs/base/common/jsonEdit.js';
import { SPEECH_LANGUAGES } from 'vs/workbench/contrib/speech/common/speechService.js';
import { checkFiles, commitProfileFiles, profileFile, profileLimit } from './profile-files.mjs';
import { decodeExtensions, encodeExtensions, installedRows, missingRows } from './profile-extensions.mjs';
import { taskRanges, taskToggles, taskVariants } from './tasks/settings.mjs';
import colorThemes from './theme-rules.json' with { type: 'json' };
import { appendShortcuts, decodeShortcuts, encodeShortcuts, shortcutRows } from './profile-shortcuts.mjs';

// Deliberately limit both directions to preferences with a known shape.
// No free-form strings, environment, paths, executable settings or workspaces.
const toggles = new Set([
  'editor.insertSpaces', 'editor.detectIndentation', 'editor.comments.insertSpace',
  'editor.comments.ignoreEmptyLines', 'editor.scrollBeyondLastLine', 'editor.smoothScrolling', 'editor.inertialScroll', 'editor.scrollPredominantAxis',
  'editor.scrollbar.scrollByPage', 'editor.scrollbar.ignoreHorizontalScrollbarInContentHeight', 'editor.overviewRulerBorder',
  'editor.columnSelection', 'editor.dragAndDrop', 'editor.scrollOnMiddleClick', 'editor.doubleClickSelectsBlock',
  'editor.roundedSelection', 'editor.selectionHighlight', 'editor.selectionHighlightMultiline',
  'editor.smartSelect.selectLeadingAndTrailingWhitespace', 'editor.smartSelect.selectSubwords',
  'editor.find.findOnType', 'editor.find.cursorMoveOnType', 'editor.find.loop', 'editor.find.closeOnResult',
  'editor.find.addExtraSpaceOnTop', 'editor.find.globalFindClipboard',
  'editor.emptySelectionClipboard', 'editor.copyWithSyntaxHighlighting', 'editor.selectionClipboard', 'editor.autoIndentOnPaste', 'editor.autoIndentOnPasteWithinString', 'editor.useTabStops',
  'accessibility.signalOptions.debouncePositionChanges',
  ...['terminal', 'diffEditor', 'diffEditorActive', 'inlineCompletions', 'keybindingsEditor', 'walkthrough', 'notebook', 'replEditor', 'hover',
    'notification', 'comments', 'debug', 'sourceControl', 'multiDiffEditorFileList', 'find', 'emptyEditorHint', 'releaseNotes'].map(name => 'accessibility.verbosity.' + name),
  'accessibility.accessibleView.closeOnKeyPress', 'accessibility.hideAccessibleView',
  'accessibility.replEditor.readLastExecutionOutput',
  'accessibility.dimUnfocused.enabled', 'accessibility.underlineLinks', 'accessibility.windowTitleOptimized',
  'accessibility.debugWatchVariableAnnouncements', 'accessibility.voice.ignoreCodeBlocks',
  'terminal.integrated.accessibleViewFocusOnCommandExecution', 'editor.screenReaderAnnounceInlineSuggestion',
  'editor.stickyTabStops', 'editor.tabFocusMode', 'editor.trimAutoWhitespace', 'editor.trimWhitespaceOnDelete',
  'editor.folding', 'files.autoGuessEncoding', 'search.followSymlinks', 'timeline.pageOnScroll',
  'remote.autoForwardPorts', 'remote.forwardOnOpen', 'remote.restoreForwardedPorts',
  'terminal.integrated.drawBoldTextInBrightColors', 'workbench.experimental.share.enabled',
  'editor.linkedEditing', 'editor.renameOnType', 'keyboard.mapAltGrToCtrlAlt',
  'editor.renderControlCharacters', 'editor.wordWrapIndicator', 'editor.largeFileOptimizations', 'editor.unicodeHighlight.ambiguousCharacters', 'editor.unicodeHighlight.invisibleCharacters',
  'editor.renderLineHighlightOnlyWhenFocus', 'editor.glyphMargin', 'editor.foldingHighlight', 'editor.foldingImportsByDefault',
  'editor.unfoldOnClickAfterEndOfLine', 'editor.showUnused', 'editor.showDeprecated',
  'editor.hideCursorInOverviewRuler', 'workbench.list.smoothScrolling', 'terminal.integrated.smoothScrolling', 'editor.mouseWheelZoom', 'terminal.integrated.mouseWheelZoom',
  'terminal.integrated.fontLigatures.enabled', 'editor.guides.indentation', 'editor.guides.highlightActiveBracketPair',
  'editor.bracketPairColorization.enabled', 'editor.bracketPairColorization.independentColorPoolPerBracketType',
  'editor.occurrencesHighlightFromAllProviders', 'editor.formatOnSave', 'editor.formatOnPaste',
  'editor.definitionLinkOpensInPeek', 'editor.stablePeek',
  'editor.codeActions.triggerOnFocusChange', 'files.autoSaveWorkspaceFilesOnly', 'files.autoSaveWhenNoErrors',
  'files.trimTrailingWhitespace', 'files.trimTrailingWhitespaceInRegexAndStrings', 'files.insertFinalNewline',
  'files.trimFinalNewlines', 'files.readonlyFromPermissions', 'files.refactoring.autoSave', 'editor.rename.enablePreview',
  'workbench.editor.centeredLayoutAutoResize', 'workbench.editor.centeredLayoutFixedWidth',
  'workbench.editor.closeEmptyGroups', 'workbench.editor.focusRecentEditorAfterClose',
  'workbench.settings.openDefaultSettings', 'workbench.settings.useSplitJSON',
  'workbench.settings.openDefaultKeybindings', 'workbench.settings.alwaysShowAdvancedSettings',
  'workbench.editor.languageDetection', 'workbench.editor.historyBasedLanguageDetection',
  'workbench.editor.preferHistoryBasedLanguageDetection',
  'workbench.editor.enablePreviewFromCodeNavigation', 'workbench.editor.revealIfOpen',
  'workbench.editor.restoreViewState', 'workbench.editor.sharedViewState', 'workbench.editor.restoreEditors',
  'workbench.editor.dragToOpenWindow', 'workbench.editor.tabActionReserveSpace',
  'workbench.editor.alwaysShowEditorActions', 'workbench.editor.decorations.badges',
  'workbench.editor.decorations.colors',
  'workbench.editor.closeOnFileDelete', 'workbench.editor.pinnedTabsOnSeparateRow', 'workbench.editor.wrapTabs',
  'workbench.editor.newTabButton',
  'workbench.experimental.modernUI', 'workbench.experimental.modernUIUppercaseViewHeaders',
  'workbench.editor.scrollToSwitchTabs', 'workbench.editor.swipeToNavigate', 'workbench.editor.highlightModifiedTabs',
  'workbench.editor.customLabels.enabled', 'workbench.editor.showIcons', 'workbench.editor.showTabIndex',
  'workbench.editor.tabActionCloseVisibility', 'workbench.editor.tabActionUnpinVisibility',
  'workbench.editor.splitOnDragAndDrop', 'workbench.editor.limit.enabled', 'workbench.editor.limit.excludeDirty',
  'workbench.editor.limit.perEditorGroup', 'workbench.editor.mouseBackForwardToNavigate',
  'window.enableMenuBarMnemonics', 'window.customMenuBarAltFocus', 'window.commandCenter', 'window.zoomPerWindow',
  'window.restoreFullscreen', 'window.nativeFullScreen', 'window.nativeTabs', 'window.clickThroughInactive', 'window.closeWhenEmpty', 'window.confirmSaveUntitledWorkspace',
  'window.doubleClickIconToClose', 'window.autoDetectColorScheme', 'window.autoDetectHighContrast',
  'workbench.layoutControl.enabled', 'workbench.navigationControl.enabled', 'workbench.view.alwaysShowHeaderActions',
  'workbench.sash.autoHideGrippers', 'workbench.statusBar.visible', 'workbench.activityBar.compact', 'workbench.activityBar.autoHide',
  'workbench.panel.showLabels', 'workbench.secondarySideBar.showLabels', 'workbench.secondarySideBar.forceMaximized', 'workbench.tips.enabled', 'workbench.welcomePage.walkthroughs.openOnInstall',
  'workbench.browser.openLocalhostLinks', 'workbench.browser.autoReloadOnFileChange', 'workbench.trustedDomains.promptInTrustedWorkspace',
  'workbench.namedLayouts.enabled', 'workbench.tree.enableStickyScroll', 'workbench.list.horizontalScrolling', 'workbench.list.scrollByPage',
  'workbench.notifications.showInTitleBar',
  'terminal.integrated.allowMnemonics', 'terminal.integrated.copyOnSelection', 'terminal.integrated.altClickMovesCursor',
  'terminal.integrated.cursorBlinking', 'terminal.integrated.enableVisualBell', 'terminal.integrated.enableBell',
  'terminal.integrated.enableNotifications', 'terminal.integrated.showLinkHover', 'terminal.integrated.inheritEnv',
  'terminal.integrated.shellIntegration.environmentReporting', 'terminal.integrated.tabs.enableAnimation',
  'terminal.integrated.showExitAlert', 'terminal.integrated.hideOnLastClosed', 'terminal.integrated.tabs.enabled',
  'terminal.integrated.ignoreBracketedPasteMode', 'terminal.integrated.sendKeybindingsToShell', 'terminal.integrated.allowChords',
  'terminal.integrated.macOptionIsMeta', 'terminal.integrated.macOptionClickForcesSelection',
  'terminal.integrated.shellIntegration.enabled', 'terminal.integrated.suggest.enabled',
  'terminal.integrated.suggest.suggestOnTriggerCharacters', 'terminal.integrated.suggest.showStatusBar',
  'terminal.integrated.suggest.upArrowNavigatesHistory', 'terminal.integrated.suggest.insertTrailingSpace',
  'terminal.integrated.stickyScroll.enabled', 'terminal.integrated.shellIntegration.showCommandGuide',
  'terminal.integrated.shellIntegration.quickFixEnabled', 'terminal.integrated.resizeDimensionsOverlay.enabled',
  'terminal.integrated.customGlyphs', 'terminal.integrated.rescaleOverlappingGlyphs',
  'terminal.integrated.enableImages', 'terminal.integrated.enableKittyKeyboardProtocol',
  'terminal.integrated.enableWin32InputMode',
  'terminal.integrated.environmentChangesRelaunch', 'terminal.integrated.useWslProfiles',
  'terminal.integrated.allowInUntrustedWorkspace', 'terminal.integrated.enablePersistentSessions',
  'notebook.globalToolbar', 'notebook.consolidatedRunButton', 'notebook.navigation.allowNavigateToSurroundingCells',
  'notebook.output.scrolling', 'notebook.output.wordWrap', 'notebook.confirmDeleteRunningCell', 'notebook.variablesView',
  'notebook.cellFailureDiagnostics', 'notebook.multiCursor.enabled', 'notebook.undoRedoPerCell',
  'notebook.compactView', 'notebook.dragAndDropEnabled', 'notebook.experimental.openGettingStarted',
  'notebook.diff.enablePreview', 'notebook.diff.overviewRuler', 'notebook.diff.ignoreMetadata', 'notebook.diff.ignoreOutputs', 'notebook.diff.experimental.toggleInline',
  'notebook.output.linkifyFilePaths', 'notebook.output.minimalErrorRendering', 'notebook.consolidatedOutputButton',
  'notebook.outline.showMarkdownHeadersOnly', 'notebook.outline.showCodeCells', 'notebook.outline.showCodeCellSymbols',
  'notebook.breadcrumbs.showCodeCells', 'notebook.gotoSymbols.showAllSymbols', 'notebook.stickyScroll.enabled',
  'notebook.formatOnSave.enabled', 'notebook.formatOnCellExecution', 'notebook.insertFinalNewline',
  'interactiveWindow.alwaysScrollOnNewCell', 'interactiveWindow.promptToSaveOnClose',
  'interactiveWindow.executeWithShiftEnter', 'interactiveWindow.showExecutionHint',
  'zenMode.fullScreen', 'zenMode.centerLayout', 'zenMode.hideStatusBar', 'zenMode.hideActivityBar',
  'zenMode.hideLineNumbers', 'zenMode.restore', 'zenMode.silentNotifications',
  'testing.automaticallyOpenPeekViewDuringAutoRun', 'testing.showCoverageInExplorer', 'testing.coverageToolbarEnabled',
  'testing.coverageMinimapEnabled', 'testing.gutterEnabled', 'testing.showAllMessages', 'testing.followRunningTest',
  'testing.alwaysRevealTestOnStateChange', 'testing.saveBeforeTest', 'comments.useRelativeTime', 'comments.visible', 'comments.maxHeight',
  'comments.collapseOnResolve',
  'debug.enableStatusBarColor', 'debug.console.closeOnEnd', 'debug.allowBreakpointsEverywhere',
  'debug.console.wordWrap', 'debug.console.historySuggestions', 'debug.console.collapseIdenticalLines',
  'debug.showVariableTypes', 'debug.focusWindowOnBreak', 'debug.focusEditorOnBreak', 'debug.openExplorerOnEnd',
  'debug.closeReadonlyTabsOnEnd', 'debug.hideSlowPreLaunchWarning', ...taskToggles,
  'debug.showBreakpointsInOverviewRuler', 'debug.showInlineBreakpointCandidates', 'debug.disassemblyView.showSourceCode',
  'debug.showSubSessionsInToolBar', 'debug.hideLauncherWhileDebugging', 'debug.terminal.clearBeforeReusing',
  'search.searchOnType', 'search.smartCase', 'search.showLineNumbers', 'search.useReplacePreview',
  'search.quickOpen.includeHistory', 'search.quickOpen.includeSymbols', 'search.quickAccess.preserveInput',
  'workbench.quickOpen.closeOnFocusLost', 'workbench.quickOpen.preserveInput', 'workbench.commandPalette.preserveInput',
  'workbench.commandPalette.experimental.suggestCommands',
  'extensions.closeExtensionDetailsOnViewChange', 'extensions.ignoreRecommendations',
  'extensions.allowOpenInModalEditor',
  'extensions.showRecommendationsOnlyOnDemand', 'extensions.autoRestart', 'extensions.experimental.issueQuickAccess',
  'search.decorations.colors', 'search.decorations.badges', 'search.seedWithNearestWord', 'search.seedOnFocus',
  'search.globalFindClipboard', 'search.experimental.useIgnoreFilesInFindFiles', 'search.experimental.closedNotebookRichContentResults',
  'search.searchEditor.focusResultsOnSearch', 'search.searchEditor.reusePriorSearchConfiguration',
  'files.enableTrash', 'explorer.compactFolders', 'explorer.sortOrderReverse', 'explorer.fileNesting.enabled',
  'explorer.fileNesting.expand', 'explorer.expandSingleFolderWorkspaces', 'explorer.enableDragAndDrop',
  'explorer.confirmDragAndDrop', 'explorer.confirmDelete', 'explorer.confirmPasteNative', 'explorer.autoOpenDroppedFile',
  'explorer.enableUndo', 'explorer.decorations.colors', 'explorer.decorations.badges', 'files.restoreUndoStack',
  'scm.graph.pageOnScroll', 'scm.graph.showIncomingChanges', 'scm.graph.showOutgoingChanges', 'scm.workingSets.enabled',
  'imageCarousel.explorerContextMenu.enabled', 'mediaPreview.video.autoPlay', 'mediaPreview.video.loop',
  'scm.compactFolders', 'scm.autoReveal', 'scm.alwaysShowActions', 'scm.alwaysShowRepositories', 'scm.repositories.explorer', 'scm.showActionButton', 'scm.showInputActionButton',
  'files.simpleDialog.enable',
  'git.openDiffOnClick', 'git.mergeEditor', 'git.showInlineOpenFileAction', 'git.alwaysShowStagedChangesResourceGroup', 'git.showCommitInput',
  'git.closeDiffOnOperation', 'git.enableSmartCommit', 'git.suggestSmartCommit', 'git.rememberPostCommitCommand', 'git.confirmSync',
  'git.enableCommitSigning', 'git.alwaysSignOff', 'git.requireGitUserConfig', 'git.allowNoVerifyCommit',
  'git.confirmNoVerifyCommit', 'git.confirmEmptyCommits', 'git.diagnosticsCommitHook.enabled', 'git.inputValidation',
  'git.discardUntrackedChangesToTrash', 'git.showReferenceDetails', 'git.pullBeforeCheckout', 'git.branchRandomName.enable',
  'git.pruneOnFetch', 'git.fetchOnPull', 'git.pullTags', 'git.replaceTagsWhenPull', 'git.autoStash', 'git.ignoreRebaseWarning',
  'git.rebaseWhenSync', 'git.followTagsWhenSync', 'git.showPushSuccessNotification', 'git.allowForcePush', 'git.confirmForcePush',
  'git.useForcePushWithLease', 'git.useForcePushIfIncludes', 'git.useCommitInputAsStashMessage',
  'git.enableStatusBarSync', 'git.enabled', 'git.autorefresh', 'git.decorations.enabled',
  'git.detectSubmodules', 'git.detectWorktrees', 'git.ignoreLimitWarning', 'git.optimisticUpdate', 'git.showProgress',
  'git.supportCancellation', 'git.timeline.showAuthor', 'git.timeline.showUncommitted',
  'editor.suggestOnTriggerCharacters', 'editor.acceptSuggestionOnCommitCharacter', 'editor.parameterHints.enabled',
  'editor.parameterHints.cycle', 'editor.inlineSuggest.suppressSuggestions', 'editor.suggest.filterGraceful',
  'editor.inlineSuggest.suppressInSnippetMode', 'editor.inlineSuggest.edits.showCollapsed',
  'editor.inlineSuggest.edits.showLongDistanceHint',
  'editor.inlineSuggest.syntaxHighlightingEnabled', 'editor.inlineSuggest.triggerCommandOnProviderChange',
  'editor.dropIntoEditor.enabled', 'editor.pasteAs.enabled',
  'editor.suggest.matchOnWordStartOnly', 'editor.suggest.localityBonus', 'editor.suggest.shareSuggestSelections',
  'editor.suggest.snippetsPreventQuickSuggestions', 'editor.suggest.reopenOnDelete', 'editor.suggest.preview',
  'editor.snippets.codeActions.enabled',
  'editor.suggest.showIcons', 'editor.suggest.showStatusBar', 'editor.suggest.showInlineDetails',
  'editor.colorDecorators', 'editor.hover.sticky', 'editor.hover.above', 'editor.hover.showLongLineWarning', 'editor.inlayHints.padding',
  'editor.codeActionWidget.showHeaders', 'editor.codeActionWidget.includeNearbyQuickFixes',
  'editor.suggest.fitWidthToDetails', 'editor.suggest.showDeprecated',
  'editor.suggest.showMethods', 'editor.suggest.showFunctions', 'editor.suggest.showConstructors', 'editor.suggest.showFields',
  'editor.suggest.showVariables', 'editor.suggest.showClasses', 'editor.suggest.showStructs', 'editor.suggest.showInterfaces',
  'editor.suggest.showModules', 'editor.suggest.showProperties', 'editor.suggest.showEvents', 'editor.suggest.showOperators',
  'editor.suggest.showUnits', 'editor.suggest.showValues', 'editor.suggest.showConstants', 'editor.suggest.showEnums',
  'editor.suggest.showEnumMembers', 'editor.suggest.showKeywords', 'editor.suggest.showWords', 'editor.suggest.showColors',
  'editor.suggest.showCustomcolors', 'editor.suggest.showFiles', 'editor.suggest.showFolders', 'editor.suggest.showReferences',
  'editor.suggest.showTypeParameters', 'editor.suggest.showSnippets', 'editor.suggest.showUsers', 'editor.suggest.showIssues',
  'editor.minimap.showRegionSectionHeaders', 'editor.minimap.showMarkSectionHeaders',
  'diffEditor.renderSideBySide', 'diffEditor.useInlineViewWhenSpaceIsLimited', 'diffEditor.ignoreTrimWhitespace',
  'diffEditor.hideUnchangedRegions.enabled', 'diffEditor.renderIndicators', 'diffEditor.renderMarginRevertIcon',
  'diffEditor.renderGutterMenu', 'diffEditor.experimental.showMoves', 'diffEditor.experimental.showEmptyDecorations',
  'diffEditor.experimental.useTrueInlineView', 'diffEditor.codeLens', 'multiDiffEditor.syncSplitView',
  'mergeEditor.showDeletionMarkers',
  'workbench.localHistory.enabled',
  'problems.visibility', 'problems.decorations.enabled', 'problems.autoReveal', 'problems.showCurrentInStatus', 'output.smartScroll.enabled', 'outline.icons', 'outline.problems.enabled', 'outline.problems.colors', 'outline.problems.badges',
  'outline.showFiles', 'outline.showModules', 'outline.showNamespaces', 'outline.showPackages',
  'outline.showClasses', 'outline.showMethods', 'outline.showProperties', 'outline.showFields',
  'outline.showConstructors', 'outline.showEnums', 'outline.showInterfaces', 'outline.showFunctions',
  'outline.showVariables', 'outline.showConstants', 'outline.showStrings', 'outline.showNumbers',
  'outline.showBooleans', 'outline.showArrays', 'outline.showObjects', 'outline.showKeys', 'outline.showNull',
  'outline.showEnumMembers', 'outline.showStructs', 'outline.showEvents', 'outline.showOperators',
  'outline.showTypeParameters', 'breadcrumbs.enabled', 'breadcrumbs.icons',
  'breadcrumbs.showInUntitledFiles', 'breadcrumbs.showEditorType',
  'breadcrumbs.showFiles', 'breadcrumbs.showModules', 'breadcrumbs.showNamespaces', 'breadcrumbs.showPackages',
  'breadcrumbs.showClasses', 'breadcrumbs.showMethods', 'breadcrumbs.showProperties', 'breadcrumbs.showFields',
  'breadcrumbs.showConstructors', 'breadcrumbs.showEnums', 'breadcrumbs.showInterfaces', 'breadcrumbs.showFunctions',
  'breadcrumbs.showVariables', 'breadcrumbs.showConstants', 'breadcrumbs.showStrings', 'breadcrumbs.showNumbers',
  'breadcrumbs.showBooleans', 'breadcrumbs.showArrays', 'breadcrumbs.showObjects', 'breadcrumbs.showKeys',
  'breadcrumbs.showNull', 'breadcrumbs.showEnumMembers', 'breadcrumbs.showStructs', 'breadcrumbs.showEvents',
  'breadcrumbs.showOperators', 'breadcrumbs.showTypeParameters',
]);
const ranges = new Map([
  ...taskRanges,
  ['accessibility.signalOptions.volume', [0, 100]], ['accessibility.voice.speechTimeout', [0, 2147483647]],
  ['accessibility.dimUnfocused.opacity', [0.2, 1]], ['editor.multiCursorLimit', [1, 100000]], ['editor.selectionHighlightMaxLength', [0, 2147483647]],
  ['editor.lineNumbersMinChars', [1, 300]], ['editor.cursorHeight', [0, 100]],
  ['editor.cursorSurroundingLines', [0, 1000]], ['editor.padding.top', [0, 1000]], ['editor.padding.bottom', [0, 1000]],
  ['editor.scrollbar.verticalScrollbarSize', [0, 1000]], ['editor.scrollbar.horizontalScrollbarSize', [0, 1000]],
  ...['editor', 'workbench.list', 'terminal.integrated'].flatMap(group => [
    [group + '.mouseWheelScrollSensitivity', [-100, 100]], [group + '.fastScrollSensitivity', [0, 100]],
  ]),
  ['workbench.tree.indent', [4, 40]], ['workbench.tree.stickyScrollMaxItemCount', [1, 1000]],
  ['editor.fontSize', [6, 100]], ['editor.codeLensFontSize', [0, 100]], ['editor.inlayHints.fontSize', [0, 100]], ['terminal.integrated.fontSize', [6, 100]],
  ['terminal.integrated.letterSpacing', [-5, 100]], ['terminal.integrated.minimumContrastRatio', [1, 21]],
  ['terminal.integrated.cursorWidth', [1, 50]], ['terminal.integrated.scrollback', [0, 100000]],
  ['terminal.integrated.persistentSessionScrollback', [0, 100000]],
  ['terminal.integrated.bellDuration', [0, 60000]], ['terminal.integrated.stickyScroll.maxLineCount', [1, 10]],
  ['terminal.integrated.localEchoLatencyThreshold', [-1, 60000]], ['terminal.integrated.tabStopWidth', [1, 1000]], ['terminal.integrated.shellIntegration.timeout', [-1, 60000]],
  ['terminal.integrated.shellIntegration.history', [0, 10000]],
  ['debug.console.fontSize', [1, 100]], ['debug.console.lineHeight', [0, 100]], ['scm.inputFontSize', [6, 100]],
  ['scm.diffDecorationsGutterWidth', [1, 5]], ['scm.inputMinLineCount', [1, 50]], ['scm.inputMaxLineCount', [1, 50]],
  ['scm.repositories.visible', [0, 100]], ['scm.graph.pageSize', [1, 1000]],
  ['debug.console.maximumLines', [1, 1000000]],
  ['git.inputValidationLength', [0, 65535]], ['git.inputValidationSubjectLength', [0, 65535]],
  ['screencastMode.verticalOffset', [0, 90]], ['screencastMode.fontSize', [20, 100]],
  ['screencastMode.keyboardOverlayTimeout', [500, 5000]], ['screencastMode.mouseIndicatorSize', [20, 100]],
  ['git.commitShortHashLength', [7, 64]], ['git.repositoryScanMaxDepth', [-1, 100]],
  ['git.statusLimit', [0, 1000000000]], ['git.similarityThreshold', [0, 100]],
  ['git.detectSubmodulesLimit', [0, 10000]], ['git.detectWorktreesLimit', [0, 10000]],
  ['notebook.output.fontSize', [0, 100]], ['notebook.output.lineHeight', [0, 100]],
  ['notebook.markup.fontSize', [0, 100]], ['notebook.markdown.lineHeight', [0, 100]],
  ['notebook.output.textLineLimit', [1, 10000]], ['notebook.backup.sizeLimit', [0, Number.MAX_SAFE_INTEGER]],
  ['editor.tabSize', [1, 64]], ['editor.foldingMaximumRegions', [10, 65000]], ['timeline.pageSize', [1, 2000]], ['remote.autoForwardPortsFallback', [0, 65535]], ['editor.lineHeight', [0, 150]], ['editor.letterSpacing', [-5, 20]],
  ['workbench.editor.tabSizingFixedMinWidth', [38, 2000]], ['workbench.editor.tabSizingFixedMaxWidth', [38, 2000]],
  ['workbench.editor.limit.value', [1, 1000]], ['workbench.sash.size', [1, 20]], ['workbench.sash.hoverDelay', [0, 2000]],
  ['workbench.sash.autoHideGrippersDelay', [0, 2147483647]],
  ['workbench.hover.delay', [0, 60000]],
  ['explorer.openEditors.visible', [1, 1000]], ['explorer.openEditors.minVisible', [0, 100]],
  ['search.searchOnTypeDebouncePeriod', [0, 60000]], ['search.maxResults', [1, 1000000]],
  ['search.searchEditor.defaultNumberOfContextLines', [0, 1000]],
  ['application.shellEnvironmentResolutionTimeout', [1, 120]],
  ['search.ripgrep.maxThreads', [0, 64]], ['workbench.commandPalette.history', [0, 1000]],
  ['editor.quickSuggestionsDelay', [0, 60000]], ['editor.suggestFontSize', [0, 1000]], ['editor.suggestLineHeight', [0, 1000]],
  ['editor.inlineSuggest.edits.longDistanceHintContextLineCount', [0, 10]], ['editor.inlineSuggest.minShowDelay', [0, 10000]], ['editor.maxTokenizationLineLength', [1, 2097152]],
  ['editor.minimap.sectionHeaderFontSize', [4, 32]], ['editor.minimap.sectionHeaderLetterSpacing', [0, 5]],
  ['editor.colorDecoratorsLimit', [1, 1000000]], ['editor.occurrencesHighlightDelay', [0, 10000]], ['editor.wordWrapColumn', [1, 1000]],
  ['diffEditor.renderSideBySideInlineBreakpoint', [0, 2147483647]], ['diffEditor.maxComputationTime', [0, 2147483647]],
  ['diffEditor.maxFileSize', [0, 2147483647]],
  ['workbench.localHistory.maxFileSize', [1, 2147483647]], ['workbench.localHistory.maxFileEntries', [0, 2147483647]],
  ['workbench.localHistory.mergeWindow', [1, 2147483647]],
  ['workbench.editorLargeFileConfirmation', [1, 1048576]],
  ...['contextLineCount', 'minimumLineCount', 'revealLineCount'].map(name =>
    ['diffEditor.hideUnchangedRegions.' + name, [1, 2147483647]]),
  ['editor.hover.delay', [0, 10000]], ['editor.hover.hidingDelay', [0, 600000]],
  ['editor.inlayHints.maximumLength', [0, 2147483647]],
]);
const weights = ['normal', 'bold', ...[1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap(n => [n * 100, String(n * 100)])];
const closing = ['always', 'languageDefined', 'beforeWhitespace', 'never'];
const goingCommands = ['', ...['referenceSearch.trigger', 'goToReferences', 'peekImplementation', 'goToImplementation',
  'peekTypeDefinition', 'goToTypeDefinition', 'peekDeclaration', 'revealDeclaration', 'peekDefinition',
  'revealDefinitionAside', 'revealDefinition'].map(name => 'editor.action.' + name)];
// Themes of extensions stay out, because a profile may come without them.
const themes = Object.keys(colorThemes);
const variants = new Map([
  ['editor.accessibilitySupport', ['auto', 'on', 'off']],
  ['accessibility.voice.speechLanguage', ['auto', ...Object.keys(SPEECH_LANGUAGES)]],
  ['editor.foldingStrategy', ['auto', 'indentation']],
  ['editor.semanticHighlighting.enabled', [true, false, 'configuredByTheme']],
  ['notebook.showCellStatusBar', ['visible', 'hidden', 'visibleAfterExecute']],
  ['remote.autoForwardPortsSource', ['process', 'output', 'hybrid']], ['remote.localPortHost', ['localhost', 'allInterfaces']],
  ...['colorTheme', 'preferredDarkColorTheme', 'preferredLightColorTheme', 'preferredHighContrastColorTheme',
    'preferredHighContrastLightColorTheme'].map(name => ['workbench.' + name, themes]),
  ['workbench.iconTheme', ['vs-seti', 'vs-minimal', 'vscode-modern-icons', 'vscode-modern-color-icons', null]],
  ['terminal.integrated.accessibleViewPreserveCursorPosition', [false, true, 'always']],
  ['editor.autoIndent', ['none', 'keep', 'brackets', 'advanced', 'full']],
  ['editor.autoClosingBrackets', closing], ['editor.autoClosingQuotes', closing], ['editor.autoClosingComments', closing],
  ['editor.autoClosingOvertype', ['always', 'auto', 'never']], ['editor.autoClosingDelete', ['always', 'auto', 'never']],
  ['editor.autoSurround', ['languageDefined', 'quotes', 'brackets', 'never']],
  ['terminal.integrated.cursorStyle', ['block', 'line', 'underline']],
  ['terminal.integrated.cursorStyleInactive', ['outline', 'block', 'line', 'underline', 'none']],
  ['terminal.integrated.defaultLocation', ['view', 'editor']],
  ['terminal.integrated.splitCwd', ['inherited', 'initial', 'workspaceRoot']],
  ['terminal.integrated.confirmOnKill', ['never', 'editor', 'panel', 'always']],
  ['terminal.integrated.confirmOnExit', ['never', 'always', 'hasChildProcesses']],
  ['terminal.integrated.hideOnStartup', ['never', 'whenEmpty', 'always']],
  ['terminal.integrated.persistentSessionReviveProcess', ['onExit', 'onExitAndWindowClose', 'never']],
  ['terminal.integrated.tabs.hideCondition', ['never', 'singleTerminal', 'singleGroup']],
  ['terminal.integrated.tabs.showActiveTerminal', ['always', 'singleTerminal', 'singleTerminalOrNarrow', 'never']],
  ['terminal.integrated.tabs.showActions', ['always', 'singleTerminal', 'singleTerminalOrNarrow', 'never']],
  ['terminal.integrated.tabs.location', ['left', 'right']],
  ['terminal.integrated.tabs.focusMode', ['singleClick', 'doubleClick']],
  ['terminal.integrated.rightClickBehavior', ['default', 'copyPaste', 'paste', 'selectWord', 'nothing']],
  ['terminal.integrated.middleClickBehavior', ['default', 'paste']],
  ['terminal.integrated.enableMultiLinePasteWarning', ['auto', 'always', 'never']],
  ['terminal.integrated.shellIntegration.decorationsEnabled', ['both', 'gutter', 'overviewRuler', 'never']],
  ['terminal.integrated.focusAfterRun', ['none', 'terminal']],
  ['terminal.integrated.localEchoEnabled', ['on', 'off', 'auto']],
  ['terminal.integrated.enableFileLinks', ['on', 'off', 'notRemote']],
  ['terminal.integrated.detectLocale', ['auto', 'off', 'on']],
  ['terminal.integrated.suggest.runOnEnter', ['never', 'exactMatch', 'exactMatchIgnoreExtension', 'always']],
  ['terminal.integrated.suggest.selectionMode', ['partial', 'always', 'never']],
  ['terminal.integrated.suggest.cdPath', ['off', 'relative', 'absolute']],
  ['editor.inlineSuggest.experimental.showOnSuggestConflict', ['always', 'never', 'whenSuggestListIsIncomplete']],
  ['editor.inlineSuggest.edits.allowCodeShifting', ['always', 'horizontal', 'never']],
  ['editor.inlineSuggest.edits.renderSideBySide', ['auto', 'never']],
  ['terminal.integrated.suggest.inlineSuggestion', ['off', 'alwaysOnTopExceptExactMatch', 'alwaysOnTop']],
  ['editor.fontWeight', weights], ['terminal.integrated.fontWeight', weights], ['terminal.integrated.fontWeightBold', weights],
  ['editor.fontLigatures', [true, false]], ['editor.fontVariations', [true, false]],
  ['editor.lineNumbers', ['off', 'on', 'relative', 'interval']],
  ['editor.formatOnSaveMode', ['file', 'modifications', 'modificationsIfAvailable']],
  ['files.autoSave', ['off', 'afterDelay', 'onFocusChange', 'onWindowChange']],
  ['files.saveConflictResolution', ['askUser', 'overwriteFileOnDisk']],
  ['files.simpleDialog.selectInitialPath', ['auto', 'on', 'off']],
  ['editor.renderWhitespace', ['none', 'boundary', 'selection', 'trailing', 'all']],
  ['editor.matchBrackets', ['always', 'near', 'never']],
  ['editor.dropIntoEditor.showDropSelector', ['afterDrop', 'never']],
  ['editor.pasteAs.showPasteSelector', ['afterPaste', 'never']],
  ['editor.minimap.autohide', ['none', 'mouseover', 'scroll']],
  ['editor.unusualLineTerminators', ['auto', 'off', 'prompt']],
  ['workbench.editor.empty.hint', ['text', 'hidden']], ['workbench.settings.editor', ['ui', 'json']],
  ...['nonBasicASCII', 'includeComments', 'includeStrings']
    .map(name => ['editor.unicodeHighlight.' + name, [true, false, 'inUntrustedWorkspace']]),
  ['editor.guides.bracketPairs', [true, false, 'active']],
  ['editor.guides.bracketPairsHorizontal', [true, false, 'active']],
  ['editor.guides.highlightActiveIndentation', [true, false, 'always']],
  ['editor.wordWrap', ['off', 'on', 'wordWrapColumn', 'bounded']],
  ['diffEditor.wordWrap', ['off', 'on', 'inherit']], ['diffEditor.hideOriginalLineNumbers', [true, false, null]],
  ...['diffEditor', 'mergeEditor'].map(group =>
    [group + '.diffAlgorithm', ['legacy', 'advanced', 'advanced-external', 'advanced-wasm']]),
  ['multiDiffEditor.experimental.variant', ['cards', 'noCards']],
  ['editor.wrappingIndent', ['none', 'same', 'indent', 'deepIndent']],
  ['editor.quickSuggestions', [true, false, 'on', 'inline', 'off', 'offWhenInlineCompletions']],
  ['editor.acceptSuggestionOnEnter', ['on', 'smart', 'off']],
  ['editor.suggestSelection', ['first', 'recentlyUsed', 'recentlyUsedByPrefix']],
  ['editor.tabCompletion', ['on', 'off', 'onlySnippets']],
  ['editor.snippetSuggestions', ['top', 'bottom', 'inline', 'none']],
  ['editor.wordBasedSuggestions', ['off', 'offWithInlineSuggestions', 'currentDocument', 'matchingDocuments', 'allDocuments']],
  ['editor.suggest.insertMode', ['insert', 'replace']],
  ['editor.hover.enabled', ['on', 'off', 'onKeyboardModifier']], ['editor.lightbulb.enabled', ['off', 'onCode', 'on']],
  ['editor.colorDecoratorsActivatedOn', ['clickAndHover', 'hover', 'click']],
  ['editor.defaultColorDecorators', ['auto', 'always', 'never']],
  ['editor.suggest.selectionMode', ['always', 'never', 'whenTriggerCharacter', 'whenQuickSuggestion']],
  ['editor.occurrencesHighlight', ['off', 'singleFile', 'multiFile']],
  ...['', 'Definitions', 'TypeDefinitions', 'Declarations', 'Implementations', 'References']
    .map(name => ['editor.gotoLocation.multiple' + name, ['peek', 'gotoAndPeek', 'goto']]),
  ...['Definition', 'TypeDefinition', 'Declaration', 'Implementation', 'Reference']
    .map(name => ['editor.gotoLocation.alternative' + name + 'Command', goingCommands]),
  ['editor.peekWidgetDefaultFocus', ['tree', 'editor']],
  ['workbench.settings.settingsSearchTocBehavior', ['hide', 'filter']],
  ['workbench.editor.openSideBySideDirection', ['right', 'down']],
  ['workbench.editor.useModal', ['off', 'some', 'all']],
  ['workbench.editor.splitInGroupLayout', ['horizontal', 'vertical']],
  ['workbench.editor.openPositioning', ['left', 'right', 'first', 'last']],
  ['workbench.editor.splitSizing', ['auto', 'distribute', 'split']],
  ['workbench.editor.titleScrollbarSizing', ['default', 'large']],
  ['workbench.editor.titleScrollbarVisibility', ['auto', 'visible', 'hidden']],
  ['workbench.editor.navigationScope', ['default', 'editorGroup', 'editor']],
  ['files.hotExit', ['off', 'onExit', 'onExitAndWindowClose']],
  ['window.restoreWindows', ['preserve', 'all', 'folders', 'one', 'none']],
  ['window.newWindowDimensions', ['default', 'inherit', 'offset', 'maximized', 'fullscreen']],
  ['window.openFilesInNewWindow', ['on', 'off', 'default']],
  ['window.openFoldersInNewWindow', ['on', 'off', 'default']],
  ['window.confirmBeforeClose', ['always', 'keyboardOnly', 'never']],
  ['update.mode', ['none', 'manual', 'start', 'default']],
  ['issueReporter.wizard.layout', ['simple', 'detailed']],
  ['issueReporter.wizard.openLocation', ['editor', 'window']],
  ['window.openWithoutArgumentsInNewWindow', ['on', 'off']],
  ['window.menuBarVisibility', ['classic', 'visible', 'toggle', 'hidden', 'compact']],
  ['window.customTitleBarVisibility', ['auto', 'windowed', 'never']],
  ['window.titleBarStyle', ['native', 'custom']],
  ['window.controlsStyle', ['native', 'custom', 'hidden']],
  ['window.menuStyle', ['custom', 'native', 'inherit']],
  ['window.dialogStyle', ['native', 'custom']],
  ['security.workspace.trust.startupPrompt', ['always', 'once', 'never']],
  ['security.workspace.trust.banner', ['always', 'untilDismissed', 'never']],
  ['security.workspace.trust.untrustedFiles', ['prompt', 'open', 'newWindow']],
  ['workbench.sideBar.location', ['left', 'right']],
  ['workbench.activityBar.location', ['default', 'top', 'bottom', 'hidden']],
  ['workbench.activityBar.iconClickBehavior', ['toggle', 'focus']],
  ['workbench.layoutControl.type', ['menu', 'toggles', 'both']],
  ['notebook.lineNumbers', ['off', 'on']],
  ['notebook.stickyScroll.mode', ['flat', 'indented']],
  ['notebook.cellToolbarVisibility', ['hover', 'click']],
  ['notebook.showFoldingControls', ['always', 'never', 'mouseover']],
  ['notebook.cellFocusIndicator', ['border', 'gutter']],
  ['notebook.cellExecutionTimeVerbosity', ['default', 'verbose']],
  ['notebook.inlineValues', ['on', 'auto', 'off']],
  ['notebook.insertToolbarLocation', ['betweenCells', 'notebookToolbar', 'both', 'hidden']],
  ['notebook.scrolling.revealNextCellOnExecute', ['fullCell', 'firstLine', 'none']],
  ['interactiveWindow.collapseCellInputCode', ['always', 'never', 'fromEditor']],
  ['accessibility.replEditor.autoFocusReplExecution', ['none', 'input', 'lastExecution']],
  ['workbench.panel.opensMaximized', ['always', 'never', 'preserve']],
  ['workbench.notifications.position', ['bottom-right', 'bottom-left', 'top-right']],
  ['workbench.startupEditor',
    ['none', 'welcomePage', 'readme', 'newUntitledFile', 'welcomePageInEmptyWorkbench', 'terminal']],
  ['workbench.reduceMotion', ['on', 'off', 'auto']],
  ['workbench.fontAliasing', ['default', 'antialiased', 'none', 'auto']],
  ['window.systemColorTheme', ['default', 'auto', 'light', 'dark']],
  ['workbench.secondarySideBar.defaultVisibility',
    ['hidden', 'visibleInWorkspace', 'visible', 'maximizedInWorkspace', 'maximized']],
  ['workbench.editor.showTabs', ['multiple', 'single', 'none']],
  ['workbench.editor.editorActionsLocation', ['default', 'titleBar', 'hidden']],
  ['workbench.editor.tabSizing', ['fit', 'shrink', 'fixed']],
  ['window.density.editorTabHeight', ['default', 'compact']], ['window.density.layout', ['default', 'compact']],
  ['workbench.experimental.modernUIEditorTabStyle', ['connected', 'pill']],
  ['workbench.editor.pinnedTabSizing', ['normal', 'compact', 'shrink']],
  ['workbench.editor.preventPinnedEditorClose', ['keyboardAndMouse', 'keyboard', 'mouse', 'never']],
  ['workbench.editor.labelFormat', ['default', 'short', 'medium', 'long']],
  ['workbench.editor.untitled.labelFormat', ['content', 'name']],
  ['workbench.editor.tabActionLocation', ['right', 'left']],
  ['workbench.editor.doubleClickTabToToggleEditorGroupSizes', ['expand', 'maximize', 'off']],
  ['zenMode.showTabs', ['multiple', 'single', 'none']],
  ['testing.automaticallyOpenTestResults',
    ['openOnTestStart', 'openOnTestFailure', 'openExplorerOnTestStart', 'neverOpen']],
  ['testing.automaticallyOpenPeekView', ['never', 'failureInVisibleDocument', 'failureAnywhere']],
  ['testing.resultsView.layout', ['treeRight', 'treeLeft']],
  ['testing.defaultGutterClickAction', ['run', 'debug', 'runWithCoverage', 'contextMenu']],
  ['testing.countBadge', ['failed', 'off', 'passed', 'skipped']],
  ['testing.displayedCoveragePercent', ['totalCoverage', 'statement', 'minimum']],
  ['comments.openPanel', ['neverOpen', 'openOnSessionStart', 'openOnSessionStartWithComments']],
  ['comments.openView', ['never', 'file', 'firstFile', 'firstFileUnresolved']],
  ['comments.thread.experimental.style', ['inline', 'floating']],
  ['comments.thread.confirmOnCollapse', ['whenHasUnsubmittedComments', 'never']],
  ['explorer.autoReveal', [true, false, 'focusNoScroll']],
  ['explorer.sortOrder', ['default', 'mixed', 'filesFirst', 'type', 'modified', 'foldersNestsFiles']],
  ['explorer.sortOrderLexicographicOptions', ['default', 'upper', 'lower', 'unicode']],
  ['explorer.openEditors.sortOrder', ['editorOrder', 'alphabetical', 'fullPath']],
  ['outline.collapseItems', ['alwaysExpand', 'alwaysCollapse']],
  ['problems.defaultViewMode', ['tree', 'table']], ['problems.sortOrder', ['severity', 'position']],
  ['search.mode', ['view', 'reuseEditor', 'newEditor']],
  ['search.quickOpen.history.filterSortOrder', ['default', 'recency']],
  ['search.searchEditor.singleClickBehaviour', ['default', 'peekDefinition']],
  ['search.searchEditor.doubleClickBehaviour', ['selectWord', 'goToLocation', 'openLocationToSide']],
  ['search.sortOrder', ['default', 'fileNames', 'type', 'modified', 'countDescending', 'countAscending']],
  ['search.defaultViewMode', ['list', 'tree']],
  ['search.collapseResults', ['auto', 'alwaysCollapse', 'alwaysExpand']],
  ['search.actionsPosition', ['auto', 'right']],
  ['explorer.confirmUndo', ['verbose', 'default', 'light']],
  ['editor.multiCursorModifier', ['ctrlCmd', 'alt']], ['editor.mouseMiddleClickAction', ['default', 'openLink', 'ctrlLeftClick']],
  ['editor.multiCursorPaste', ['spread', 'full']],
  ['editor.selectedTextMatchMode', ['findOptions', 'caseSensitive', 'caseInsensitive']],
  ['editor.find.seedSearchStringFromSelection', ['never', 'always', 'selection']],
  ['editor.find.autoFindInSelection', ['never', 'always', 'multiline']],
  ['editor.find.history', ['never', 'workspace']], ['editor.find.replaceHistory', ['never', 'workspace']],
  ['editor.renderLineHighlight', ['none', 'gutter', 'line', 'all']], ['editor.renderFinalNewline', ['on', 'off', 'dimmed']],
  ['editor.showFoldingControls', ['always', 'never', 'mouseover']], ['editor.cursorSmoothCaretAnimation', ['off', 'explicit', 'on']],
  ['editor.renderValidationDecorations', ['editable', 'on', 'off']],
  ['editor.cursorSurroundingLinesStyle', ['default', 'all']],
  ['editor.scrollbar.vertical', ['auto', 'visible', 'hidden']], ['editor.scrollbar.horizontal', ['auto', 'visible', 'hidden']],
  ['workbench.list.defaultFindMode', ['highlight', 'filter']],
  ['workbench.list.defaultFindMatchType', ['fuzzy', 'contiguous']],
  ['workbench.list.typeNavigationMode', ['automatic', 'trigger']],
  ['workbench.list.openMode', ['singleClick', 'doubleClick']],
  ['breadcrumbs.filePath', ['on', 'off', 'last']],
  ['breadcrumbs.symbolPath', ['on', 'off', 'last']],
  ['breadcrumbs.symbolSortOrder', ['position', 'name', 'type']],
  ['workbench.list.multiSelectModifier', ['ctrlCmd', 'alt']],
  ['workbench.tree.expandMode', ['singleClick', 'doubleClick']],
  ['workbench.tree.renderIndentGuides', ['none', 'onHover', 'always']],
  ['explorer.incrementalNaming', ['simple', 'smart', 'disabled']],
  ['explorer.copyPathSeparator', ['auto', '/', '\\']],
  ['explorer.copyRelativePathSeparator', ['auto', '/', '\\']],
  ['terminal.explorerKind', ['integrated', 'external', 'both']],
  ['scm.diffDecorations', ['all', 'gutter', 'overview', 'minimap', 'none']],
  ['scm.diffDecorationsGutterVisibility', ['always', 'hover']], ['scm.diffDecorationsGutterAction', ['diff', 'none']],
  ['scm.diffDecorationsIgnoreTrimWhitespace', ['true', 'false', 'inherit']],
  ['scm.defaultViewMode', ['list', 'tree']], ['scm.defaultViewSortKey', ['path', 'name', 'status']],
  ['scm.countBadge', ['all', 'focused', 'off']], ['scm.providerCountBadge', ['hidden', 'auto', 'visible']],
  ['scm.repositories.sortOrder', ['discovery time', 'name', 'path']],
  ['scm.repositories.selectionMode', ['multiple', 'single']], ['scm.graph.badges', ['all', 'filter']],
  ['scm.workingSets.default', ['empty', 'current']],
  ['git.untrackedChanges', ['mixed', 'separate', 'hidden']], ['git.countBadge', ['all', 'tracked', 'off']],
  ['git.smartCommitChanges', ['all', 'tracked']], ['git.promptToSaveFilesBeforeCommit', ['always', 'staged', 'never']],
  ['git.postCommitCommand', ['none', 'push', 'sync']], ['git.promptToSaveFilesBeforeStash', ['always', 'staged', 'never']],
  ['git.branchSortOrder', ['committerdate', 'alphabetically']], ['git.timeline.date', ['committed', 'authored']],
  ['git.openAfterClone', ['always', 'alwaysNewWindow', 'whenNoFolderOpen', 'prompt']],
  ['git.autoRepositoryDetection', [true, false, 'subFolders', 'openEditors']],
  ['git.openRepositoryInParentFolders', ['always', 'never', 'prompt']],
  ['git.branchProtectionPrompt', ['alwaysCommit', 'alwaysCommitToNewBranch', 'alwaysPrompt']],
  ['terminal.sourceControlRepositoriesKind', ['integrated', 'external', 'both']],
  ['debug.inlineValues', ['off', 'on', 'auto']],
  ['debug.autoExpandLazyVariables', ['auto', 'on', 'off']],
  ['debug.console.acceptSuggestionOnEnter', ['off', 'on']],
  ['debug.onTaskErrors', ['prompt', 'debugAnyway', 'showErrors', 'abort']],
  ['debug.saveBeforeStart', ['allEditorsInActiveGroup', 'nonUntitledEditorsInActiveGroup', 'none']],
  ['debug.confirmOnExit', ['never', 'always']], ...taskVariants,
  ['debug.toolBarLocation', ['floating', 'docked', 'commandCenter', 'hidden']],
  ['debug.breakpointsView.presentation', ['list', 'tree']],
  ['debug.gutterMiddleClickAction', ['logpoint', 'conditionalBreakpoint', 'triggeredBreakpoint', 'none']],
]);

function safeSetting(key, value) {
  if (toggles.has(key)) return typeof value === 'boolean';
  if (variants.has(key)) return variants.get(key).includes(value);
  const range = ranges.get(key);
  const fits = Number.isInteger(value) || key === 'accessibility.dimUnfocused.opacity' && Number.isFinite(value);
  return !!range && fits && value >= range[0] && value <= range[1];
}

// setKeysForSync is permission to offer a choice, not permission to transfer
// arbitrary credentials, provider blobs or free-form text. Accept only small
// preference scalars, including common enum values.
const enums = new Set(['on', 'off', 'enabled', 'disabled', 'auto', 'default', 'system',
  'dark', 'light', 'compact', 'comfortable', 'small', 'medium', 'large', 'left', 'right',
  'top', 'bottom', 'always', 'never', 'none', 'all', 'list', 'tree', 'grid', 'single', 'multiple']);
function safeState(key, value) {
  return /^[A-Za-z][\w.-]{0,79}$/.test(key) &&
    !/auth|token|credential|pass|secret|cookie|session|private|key|account|identity|email|user|login|bearer|header|cert|connection|otp|pin|(?:^|[._-])(?:code|id|url|uri|env|path|constructor|prototype)(?:$|[._-])/i.test(key) &&
    (typeof value === 'boolean' || (Number.isInteger(value) && Math.abs(value) <= 10000) || enums.has(value));
}

function object(value) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('Expected profile object');
  return value;
}

function json(text) {
  if (typeof text !== 'string' || Buffer.byteLength(text) > profileLimit) throw new Error('Invalid profile data');
  return object(JSON.parse(text.replace(/^\uFEFF/, '')));
}

function settingsObject(text) {
  if (typeof text !== 'string') throw new Error('Invalid settings data');
  const errors = [];
  const result = parse(text.trim() || '{}', errors, { allowTrailingComma: true });
  if (errors.length) throw new Error('Invalid settings data');
  return object(result);
}

// Code OSS serializes each resource independently inside the .code-profile
// template. Global storage values are the JSON strings used by Memento.
function decode(content) {
  const template = json(content);
  if (typeof template.name !== 'string' || !template.name.trim()) throw new Error('Invalid profile name');
  const settings = template.settings === undefined ? null : json(template.settings).settings;
  const storage = template.globalState === undefined ? {} : object(json(template.globalState).storage);
  const shortcuts = template.keybindings === undefined ? undefined : decodeShortcuts(json(template.keybindings));
  const extensions = template.extensions === undefined ? [] : decodeExtensions(template.extensions);
  return { settings: settings === null ? {} : settingsObject(settings), storage, shortcuts, extensions };
}

function encode(selected) {
  const profile = { name: 'Default' };
  const settings = {}, storage = new Map(), shortcuts = [];
  const extensions = selected.filter(row => row.extension);
  for (const { id, key, value, shortcut, extension } of selected) {
    if (extension) continue;
    if (shortcut) shortcuts.push(value);
    else if (!id) settings[key] = value;
    else {
      if (!storage.has(id)) storage.set(id, {});
      storage.get(id)[key] = value;
    }
  }
  if (Object.keys(settings).length) profile.settings = JSON.stringify({ settings: JSON.stringify(settings) });
  if (shortcuts.length) profile.keybindings = encodeShortcuts(shortcuts);
  if (storage.size) profile.globalState = JSON.stringify({
    storage: Object.fromEntries([...storage].map(([id, values]) => [id, JSON.stringify(values)])),
  });
  if (extensions.length) profile.extensions = encodeExtensions(extensions);
  return JSON.stringify(profile);
}

function edit(file, values, settings) {
  const bom = file.text?.startsWith('\uFEFF') ? '\uFEFF' : '';
  let text = file.text?.slice(bom.length) || '{}';
  const format = { tabSize: 2, insertSpaces: true, eol: text.includes('\r\n') ? '\r\n' : '\n' };
  const read = settings ? settingsObject : json;
  const expected = read(text);
  for (const [key, value] of values) {
    expected[key] = value;
    text = applyEdits(text, setProperty(text, [key], value, format));
  }
  if (!isDeepStrictEqual(read(text), expected)) throw new Error('Profile update would change other values');
  return bom + text;
}

export function profilePlan({ settings, profileStorage }, content) {
  const incoming = content === undefined ? undefined : decode(content);
  const choices = [];
  let shortcuts = [], omitted = 0, off = 0, note = '';
  function collect(file, source, selection) {
    const { id, keys } = selection ?? {};
    const local = file.text === undefined ? {} : (id ? json : settingsObject)(file.text);
    const safe = id ? safeState : safeSetting;
    for (const [key, value] of Object.entries(source ?? local)) {
      if ((keys && !keys.has(key)) || !safe(key, value)) continue;
      const before = Object.hasOwn(local, key) ? local[key] : undefined;
      if (incoming && (before === value || (before !== undefined && !safe(key, before)))) continue;
      const preview = incoming ? (JSON.stringify(before) ?? '(unset)') + ' → ' : '';
      choices.push({ id, key, value, file, selection, label: (id ? id + ' / ' : '') + key,
        description: preview + JSON.stringify(value) });
      if (choices.length > 1024) throw new Error('Too many profile entries');
    }
  }
  if (!incoming || Object.keys(incoming.settings).length) collect(profileFile(settings.userFile), incoming?.settings);
  for (const selection of profileStorage.selections()) {
    if (incoming && !Object.hasOwn(incoming.storage, selection.id)) continue;
    collect(profileFile(selection.path), incoming ? json(incoming.storage[selection.id]) : undefined, selection);
  }

  // A linked or malformed keybindings.json must not block other preferences.
  if (incoming?.shortcuts?.compatible === false) {
    if (incoming.shortcuts.rules.length) note = 'Shortcuts from another operating system are left out.';
  } else if (!incoming || incoming.shortcuts) {
    try {
      const file = profileFile(process.env.CODE_GPUI_USER_KEYBINDINGS || join(dirname(settings.userFile), 'keybindings.json'));
      ({ rows: shortcuts, omitted } = shortcutRows(file, incoming?.shortcuts));
    } catch { note = 'Shortcuts are left out. Check keybindings.json.'; }
  }

  function registrations(rows) {
    const checks = new Set();
    for (const { selection } of rows) {
      if (!selection) continue;
      if (!selection.valid()) throw new Error('Profile selection changed');
      checks.add(selection.registration);
    }
    return checks;
  }

  return {
    choices,
    shortcuts: shortcuts.map(row => row.value),
    // Every export can have them, an import only if the profile has some.
    extensions: !incoming || incoming.extensions.length > 0,
    get note() {
      return [note || (omitted ? omitted + (omitted === 1 ? ' shortcut is' : ' shortcuts are') + ' left out.' : ''),
        off ? off + (off === 1 ? ' extension is' : ' extensions are') + ' off in the profile and left out.' : '',
      ].filter(Boolean).join(' ');
    },
    addExtensions(installed) {
      if (!incoming) return void choices.push(...installedRows(installed));
      const missing = missingRows(incoming.extensions, installed);
      choices.push(...missing.rows);
      off = missing.omitted;
    },
    // The workbench knows which conditions it can evaluate and what else uses
    // the same keys. A null reply marks a shortcut that would never run here.
    addShortcuts(replies) {
      if (!Array.isArray(replies) || replies.length !== shortcuts.length ||
          replies.some(reply => reply !== null && typeof reply !== 'string')) throw new Error('Invalid shortcut review');
      for (const [index, row] of shortcuts.entries()) {
        const overlap = replies[index]?.replace(/[\p{C}\p{Zl}\p{Zp}]/gu, '').slice(0, 240);
        if (overlap === undefined) omitted++;
        else choices.push({ ...row, description: row.description + (incoming && overlap ? '. ' + overlap : '') });
      }
      shortcuts = [];
    },
    export(rows) {
      checkFiles(new Set(rows.flatMap(row => row.file ?? [])));
      checkFiles(registrations(rows));
      return encode(rows);
    },
    import(rows) {
      const changes = new Map();
      for (const { id, file, key, value, shortcut } of rows.filter(row => !row.extension)) {
        if (!changes.has(file)) changes.set(file, { file, id, shortcut, values: new Map() });
        const { values } = changes.get(file);
        values.set(shortcut ? values.size : key, value);
      }
      const updates = [...changes.values()].map(({ file, id, shortcut, values }) => ({
        file, id, shortcut, text: shortcut ? appendShortcuts(file, [...values.values()]) : edit(file, values, !id),
      }));
      commitProfileFiles(updates, registrations(rows));
      return updates;
    },
  };
}
