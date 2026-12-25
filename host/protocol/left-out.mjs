// Names in the sources of Code OSS that this app will not get, each group with
// its reason. Be strict: what somebody could miss stays in the tables of
// `parity.md`. A name that ends in `*` stands for all names that start so.
export const leftOut = [
  ['Tasks', 'VS Code declares this setting and never reads it: nothing measures how long an extension needs for its tasks.', 'task.slowProviderWarning'],
  ['Tasks', 'The programs of tasks end with the app, so there is none to connect to again.', 'task.reconnection'],
  ['Names of parts', 'They name an editor, a view, a log, a stored value or a line of a menu that only tells a state, or nothing in VS Code uses them, or their key does nothing. The command that shows a view is its name with `.focus`, and the tables count that.', `
    debug.hoverWidget debug.replAccessibilityAnnouncer editor.action.goToLocation externalCommand notebook.cell.nullAction
    notebook.contrib.editorStatus notebook.diff.cell.switchOutputRenderingStyle notebook.editor.contrib.emptyCellEditorHint
    notebook.rendering scm.input.lastActionId terminal.integrated.shellIntegration.showWelcome terminal.integrated.tabFocusMode
    update.cancelling update.checking update.downloading update.updating
    workbench.action.terminal.focusInstance workbench.action.terminal.revealCommand
    workbench.debug.disassemblyView workbench.panel.testResults.view workbench.view.remote workbench.view.testCoverage`],
  ['Developer tools of Electron', 'They look into the web page that a window of VS Code is. A window of this app is no web page.', `
    application.experimental.rendererProfiling debug.attachToCurrentCodeRenderer editor.action.debugEditorGpuRenderer
    execCopy execCut execPaste workbench.action.configureRuntimeArguments workbench.action.debugExtensionHostAndRenderer
    workbench.action.debugRenderer workbench.action.showContentTracing workbench.action.showGPUInfo
    workbench.action.startHeapTracing workbench.action.startTracing workbench.action.stopTracing
    workbench.action.terminal.showTextureAtlas workbench.action.toggleDevTools workbench.extensions.action.devtoolsExtensionHost`],
  ['Tools to build VS Code', 'They show or reset what goes on inside of VS Code, for the people who write it.', `
    developer.* editor.action.inlineSuggest.dev.* editor.inlayHints.Reset merge.dev.* multiDiffEditor.openLayoutDebug
    notebook.clearNotebookEdtitorTypeCache notebook.developer.* notebook.inspectLayout notebook.toggleLayoutTroubleshoot
    onboarding.developerMode onboarding.developerModeVariations perf.*
    terminal.integrated.developer.* workbench.action.onboarding.resetShownState workbench.action.pauseSocketWriting
    workbench.action.removeLargeStorageDatabaseEntries workbench.action.snapshotTrackedDisposables
    workbench.action.startTrackDisposables workbench.action.stopTrackDisposables workbench.action.toggleNotebookClipboardLog
    workbench.action.triggerReconnect workbench.action.welcomeOnboarding2026 workbench.notebook.layout.gettingStarted`],
  ['How VS Code works inside', 'They choose between two ways in which VS Code does the same work. This app has one way, with the same result.', `
    editor.dirtyDiff.useDiffPackage diffEditor.experimental.verifyDiffSampleRate editor.editContext
    editor.experimental.asyncTokenization* editor.experimental.editorView* editor.experimental.preferTreeSitter.*
    editor.experimentalGpuAcceleration editor.experimentalWhitespaceRendering editor.minimalEdits.useDiffPackage
    editor.renderRichScreenReaderContent editor.textMateWebAssembly http.electronFetch issueReporter.wizard.enabled
    terminal.integrated.gpuAcceleration
    workbench.action.terminal.restartPtyHost workbench.enableExperiments`],
  ['VS Code in a browser', 'They only do something when a browser shows VS Code as a page.', `
    explorer.download explorer.upload issueReporter.experimental.webReporter keyboard.layout
    workbench.action.remote.showWebStartEntryActions workbench.action.resetUserData
    workbench.experimental.requestHidDevice workbench.experimental.requestSerialPort workbench.experimental.requestUsbDevice
    workbench.extensions.action.openInstalledWebExtensionsResource`],
  ['Remote machines', 'This app opens folders of this computer. A window for another machine needs a server that only VS Code has.', `
    http.useLocalProxyConfiguration notebook.experimental.remoteSave remote.autoForwardPorts* remote.defaultExtensionsIfInstalledLocally
    remote.downloadExtensionsLocally remote.forwardOnOpen remote.localPortHost remote.restoreForwardedPorts
    remoteExplorer.toggleForwardedPortsView security.promptForRemoteFileProtocolHandling terminal.integrated.localEcho* workbench.action.files.openLocalFile
    workbench.action.files.openLocalFileFolder workbench.action.files.openLocalFolder workbench.action.files.saveLocalFile
    workbench.action.openRemoteSettings workbench.action.openRemoteSettingsFile
    workbench.action.remote.extensions workbench.action.terminal.newLocal
    workbench.browser.enableRemoteProxy workbench.extensions.actions.installLocalExtensionsInRemote
    workbench.extensions.installLocalExtensions workbench.remote.action.closeUnusedPorts
    workbench.remoteIndicator.showExtensionRecommendations workbench.remoteTunnel.*`],
  ['Services of Microsoft', 'They belong to an account at Microsoft and its sync of settings, to the rules that a company sets for it, or to pages about VS Code.', `
    extensions.experimental.marketplaceDeprecation extensions.gallery.authProvider extensions.gallery.serviceUrl workbench.accounts.showAvatar workbench.action.openNewsletterSignupUrl
    workbench.action.openPrivacyStatementUrl workbench.action.openYouTubeUrl
    workbench.action.syncAccountPolicy workbench.actions.accounts.signIn workbench.extensions.action.installAndDonotSync
    workbench.extensions.action.installPrereleaseAndDonotSync
    workbench.extensions.actions.gallery.signIn workbench.getCodeExchangeProxyEndpoints
    workbench.views.extensions.marketplaceAccess.focus`],
  ['Services of Microsoft', 'Only the gallery of Microsoft has a list of featured extensions. With another gallery VS Code hides this command too.', 'extensions.filter.featured'],
  ['Updates from Microsoft', 'They choose how the server of Microsoft hands out VS Code, show a video about it, or restart the app without a click. This app takes its versions from its releases on GitHub, and only restarts when somebody says so.', `
    update.channel update.enableEarlyStaging update.restartWhenIdle update.showReleaseHighlightsVideo`],
  ['Help of an AI', 'They need the chat of VS Code, its agents or its extension for speech.', `
    accessibility.signals.confetti accessibility.signals.dictationDisconnected accessibility.signals.editsKept accessibility.signals.editsUndone
    accessibility.signals.voice* accessibility.verbosity.browserElementCommenting accessibility.verbosity.customizationDiscovery
    accessibility.verbosity.customizationMigrations accessibility.verbosity.mcpServerConfiguration
    accessibility.verbosity.sandboxProfiles accessibility.voice.autoSynthesize editor.action.inlineSuggest.renameSymbol notebook.experimental.generate scm.editor.triggerSetup scm.input.triggerSetup search.action.searchWithAI
    search.searchView.keywordSuggestions search.searchView.semanticSearchBehavior settings.action.toggleAiSearch
    terminal.integrated.initialHint
    workbench.action.askVScode workbench.action.editorDictation.* workbench.action.returnToPrimaryFolderLocation
    workbench.action.switchFolderLocation workbench.action.terminal.startVoice workbench.action.terminal.stopVoice
    workbench.action.toggleModalEditorSidebar workbench.commandPalette.experimental.enableNaturalLanguageSearch
    workbench.hover.reducedDelay
    workbench.settings.enableNaturalLanguageSearch workbench.settings.showAISearchToggle
    workbench.mcp.* workbench.views.mcp.installed.focus workbench.views.mcp.marketplace.focus`],
  ['Tours of VS Code', 'They show what is new in VS Code, nearly always Chat and agents, or start an example from its own release notes. The welcome page and its guides are there without them.', `
    onboarding.enabled onboarding.spotlight.* workbench.action.onboarding.tryFeature workbench.welcomePage.experimentalOnboarding`],
  ['The window of agent sessions', 'They give hints about the parts of the window that only shows sessions of agents, or move the parts of its grid. The other windows of VS Code leave them out of the list of commands, and a shortcut for them only tells a screen reader that nothing can move there.', `
    accessibility.verbosity.automations accessibility.verbosity.connectionDiagnostics accessibility.verbosity.emptyFileEditorSearch
    accessibility.verbosity.newSessionWelcome accessibility.verbosity.remotes accessibility.verbosity.session*
    workbench.action.moveEditorIntoNewPart* workbench.action.moveEditorToPart workbench.action.movePart*`],
  ['Always so in this app', 'They ask for something that this app does anyway: a program that you debug gets a new terminal, no part of a window looks like frosted glass, nothing on the welcome page moves by itself, the system looks for ligatures in the font, and on Wayland the keys come from the compositor.', `
    debug.terminal.clearBeforeReusing keyboard.waylandKeymap terminal.integrated.fontLigatures.fallbackLigatures
    workbench.reduceTransparency workbench.welcomePage.preferReducedMotion`],
  ['Old names', 'VS Code only says that this name is old, and nothing reads it. Its five followers work.', 'editor.gotoLocation.multiple'],
  ['Old names', 'VS Code reads this one only when `workbench.list.defaultFindMode` has no valid value. That setting works here.', 'workbench.list.keyboardNavigation'],
  ['Screen readers', 'VS Code gives a screen reader some lines of a text at a time, and this says how many. Here it gets all lines of a text up to 1 MB.', 'editor.accessibilityPageSize'],
  ['Pages in the app', 'VS Code shows a still picture of a page while a menu covers it, and makes that picture darker. Here the page goes on beside the menu.', 'workbench.browser.dimOnOverlay'],
  ['Window', 'The bars and the panel of the app are flat, so none of them throws a shadow on the editor.', 'workbench.shadows'],
  ['Window', 'An experiment that is off in VS Code. It shows the colors and the icons of a terminal in one panel beside the menu, and a menu of the system has no room for that. Change Color... and Change Icon... are two items here.', `
    accessibility.verbosity.appearanceCustomization workbench.appearanceCustomization.enabled workbench.appearanceCustomization.layout`],
  ['Window', 'GPUI can blur the desktop behind a window, but not what is behind a menu or a list in it.', `
    workbench.experimental.modernUIFrostedGlass workbench.experimental.modernUIFrostedGlassOpacity
    workbench.modernUIFrostedGlass workbench.modernUIFrostedGlassOpacity`],
].map(([title, why, names]) => ({ title, why, names: names.trim().split(/\s+/) }));

/** Why some names stay in the tables of missing ones. */
export const reasons = [
  ['The text editor gives all lines the same height, and all letters the same font and size.', 'editor.allowVariableLineHeights editor.allowVariableFonts editor.allowVariableFontsInAccessibilityMode'],
  ['The font says how wide a letter is, also one that takes the place of two.', 'editor.fullwidthCharacterWidth'],
  ['The text editor always joins cursors that meet.', 'editor.multiCursorMergeOverlapping'],
  ['It needs the console of Windows Terminal, which the app does not bring. It uses the one of Windows.', 'terminal.integrated.windowsReparentConsoleWindow'],
  ['A new file without a name has no other editor here, so the list would only have the language, which the line already offers.', 'workbench.editor.experimental.emptyEditorHintActions workbench.editor.experimental.emptyEditorHintOpenInMarkdownEditor'],
  ['Extensions fill the menu of this button (`scm/inputBox`) with a proposal of the API, and mostly for Git. The view for Git has no menus of extensions yet.', 'scm.showInputActionButton'],
  ['The app draws the title bar of its windows itself, and the library below it then hides the tabs of macOS.', 'window.nativeTabs workbench.action.mergeAllWindowTabs workbench.action.moveWindowTabToNewWindow workbench.action.newWindowTab workbench.action.showNextWindowTab workbench.action.showPreviousWindowTab workbench.action.toggleWindowTabsBar'],
  ['Search reads a closed notebook as a text file, and has no results for its cells.', 'search.experimental.closedNotebookRichContentResults'],
  ['The text editor always leaves the same small space after the longest line.', 'editor.scrollBeyondLastColumn'],
  ['The window draws all its text in one way, which the system chooses.', 'terminal.integrated.fontRendering'],
  ['How wide a character of a terminal is comes from the tables of the library that reads its output.', 'terminal.integrated.unicodeVersion'],
  ['Terminals use the console that is a part of Windows. The app brings no other one.', 'terminal.integrated.windowsUseConptyDll terminal.integrated.windowsReparentConsoleWindow'],
  ['The library that reads the output of terminals does not tell which text shall blink.', 'terminal.integrated.textBlinking'],
  ['Which code a test is about, and which tests a piece of code has, comes from an extension that uses an unfinished part of the API (`testRelatedCode`). VS Code brings none along, and these commands do nothing without one.', 'testing.goToRelatedCode testing.goToRelatedTest testing.peekRelatedCode testing.peekRelatedTest'],
  ['The symbols that changed in a file come from an extension that uses an unfinished part of the API (`structuralDiff`). VS Code brings none along, and shows nothing without one.', 'scm.structuralDiff.enabled workbench.scm.action.toggleShowStructuralDiff'],
  ['VS Code always uses `accessibility.verbosity.inlineCompletions` in its place, which this app has too.', 'editor.inlineCompletionsAccessibilityVerbose'],
  ['It only adds something to the numbers that VS Code sends to Microsoft.', 'editor.inlineSuggest.experimental.emptyResponseInformation'],
  ['A sign at the edge of the text says where a suggested change outside of the screen is. There is no preview of its lines.', 'editor.inlineSuggest.edits.longDistanceHintContextLineCount editor.inlineSuggest.edits.showLongDistanceHint'],
  ['The report of an issue takes a picture of the whole window at once. There is no tool to choose a part, so there is no help for one.', 'accessibility.verbosity.screenshotTool'],
  ['Sharing is a command here. The title bar has no button for it that could be hidden.', 'toggle.workbench.experimental.share.enabled'],
  ['The library that draws the windows cannot put anything on the Touch Bar of a Mac.', 'keyboard.touchbar.enabled keyboard.touchbar.ignored'],
  ['On macOS the window gets a swipe as the back and forward buttons of a mouse, so it cannot tell them apart. `workbench.editor.mouseBackForwardToNavigate` decides about both.', 'workbench.editor.swipeToNavigate'],
  ['The text editor has no space between its letters that could change.', 'editor.letterSpacing'],
  ['The text editor chooses itself where a long line goes on below. It measures the letters for that, and has no other rules for Chinese, Japanese and Korean text or for a written line break.', 'editor.wordBreak editor.wrapOnEscapedLineFeeds editor.wrappingStrategy'],
  ['The system tells the app which key was pressed and what it writes. The app can neither read the keys by their place nor choose another layout.', 'keyboard.dispatch workbench.action.openKeyboardLayoutPicker'],
  ['For `@workspaceUnsupported`, VS Code shows one more list with the extensions that its groups below have too. The app only has the groups, and they have commands of their own.', 'workbench.views.extensions.searchWorkspaceUnsupported.focus'],
  ['The report of an issue can have screenshots, but the app cannot record the screen.', 'workbench.action.issueReporter.toggleRecording'],
].map(([why, names]) => ({ why, names: names.split(' ') }));

/** Parts of the sources that go to a group as a whole. */
export const areas = { standalone: 'The editor of a web page', sessionChanges: 'Help of an AI' };
leftOut.splice(4, 0, {
  title: 'The editor of a web page', why: 'They belong to Monaco, the editor that other web pages embed. VS Code itself has its own ones.', names: [],
});

/** Buttons that Code OSS gives an ID. No shortcut can run them. Here they are
 * looked up by their label in the file that has them. */
export const buttons = new Map(Object.entries({
  'src/workbench/diff/toolbar.rs': { 'diffEditor.viewMode.inlineTemporary': 'Inline (Temporary)' },
  'src/workbench/view/notice_view.rs': {
    'workbench.action.configureDoNotDisturbMode': 'Configure Do Not Disturb...', 'workbench.action.configureNotification': 'More Actions...',
    'workbench.action.configureNotificationsPosition': 'Configure Notifications Position...',
  },
  'src/workbench/view/activity_bar.rs': {
    'workbench.action.activityBar.size.compact': 'Compact', 'workbench.action.activityBar.size.default': 'Default',
  },
  'src/workbench/notices.rs': { 'workbench.action.copyNotificationMessage': 'Copy Text' },
  'src/workbench/terminals/closing.rs': { 'workbench.action.terminal.launchHelp': 'Open Help' },
  'src/workbench/terminals/signs.rs': { 'workbench.action.terminal.learnMore': 'Learn About Shell Integration' },
  'src/workbench/debug/commands.rs': { 'workbench.debug.action.editBreakpointAction': 'Edit {}…' },
  'src/workbench/view/open_editors_view.rs': { 'workbench.files.action.closeGroup': 'Close Group' },
  'src/workbench/languages.rs': { 'workbench.action.showLanguageExtensions': 'Search Marketplace Extensions for' },
  'src/workbench/unopened.rs': {
    'workbench.action.openLargeFile': 'Open Anyway', 'workbench.action.configureEditorLargeFileConfirmation': 'Configure Limit',
    'workbench.files.action.createMissingFile': 'Create File', 'workbench.files.action.openFolder': 'Open Folder',
    'workbench.files.action.reveal': 'Reveal Folder',
  },
  'src/workbench/view/profile_page.rs': { deleteTrustedUri: 'Delete Path' },
  'src/workbench/saving/conflict.rs': {
    'workbench.action.files.revertEditors': 'Revert', 'workbench.action.files.saveEditors': 'Retry',
    'workbench.files.action.configureSaveConflict': 'Configure', 'workbench.files.action.resolveConflict': 'Compare',
    'workbench.files.action.resolveConflictLearnMore': 'Learn More',
    'workbench.files.action.resolveConflictLearnMoreDoNotShowAgain': "Don't Show Again",
    'workbench.files.action.revertModel': 'Revert', 'workbench.files.action.saveIgnoreModifiedSince': 'Overwrite',
    'workbench.files.action.saveModel': 'Retry', 'workbench.files.action.saveModelAs': 'Save As...',
    'workbench.files.action.saveModelElevated': 'Retry as {who}...', 'workbench.files.action.unlock': 'Overwrite',
  },
}).flatMap(([file, labels]) => Object.entries(labels).map(([id, label]) => [id, [file, label]])));

/** Commands that work without being in a list of the app or of the host: an
 * extension or a page of the app runs them. */
export const direct = new Map(Object.entries({
  'editor.action.hideLongLineWarningHover': 'src/workbench/hovers/keys.rs', 'editor.emmet.action.expandAbbreviation': 'host/build-emmet.mjs',
  'workbench.action.auxiliarybar.toggleShowLabels': 'src/workbench/arrangement.rs', 'workbench.action.panel.toggleShowLabels': 'src/workbench/arrangement.rs',
  'vscode.diff': 'host/src/host.mjs',
  'vscode.newWindow': 'host/src/window-commands.mjs', 'vscode.open': 'host/src/host.mjs',
  'vscode.openFolder': 'host/src/window-commands.mjs',
  'workbench.debug.viewlet.action.copyWorkspaceVariableValue': 'src/workbench/notebook/variables.rs', 'workbench.action.share': 'host/src/share.mjs',
}));
