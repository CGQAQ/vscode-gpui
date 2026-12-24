// Places that can have the keyboard: what VS Code's conditions say there, the
// elements of the app around it, and the app's own lists of keys that apply.
// A name that is only listed for other places is false. All other names, such
// as `editorReadonly`, depend on more than the place.
const text = 'textInputFocus inputFocus editorTextFocus editorFocus';
const box = 'inputFocus';
const list = 'listFocus';
const file = 'activeEditor=workbench.editors.files.textFileEditor editorIsOpen';
const editor = ['CodeTextEditor', 'Input'];
const lists = ['list', 'sticky row'];
const place = (name, facts, elements = [], tables = []) => ({
  name, elements: ['Workbench', ...elements],
  // What a text field has works in every one.
  tables: elements.includes('Input') ? [...tables, 'text', 'text field'] : tables,
  facts: Object.fromEntries(facts.split(/\s+/).filter(Boolean).map(fact => { const [key, value] = fact.split('='); return [key, value ?? true]; })),
});

export const places = [
  place('an empty window', 'activeEditorGroupEmpty', [], ['empty editor']),
  place('a text', `${text} ${file}`, editor,
    ['text', 'suggestions', 'linked editing', 'choices of a paste', 'column selection', 'empty editor', 'color', 'hover', 'change of a line', 'exception']),
  place('a comparison', `${text} isInDiffEditor textCompareEditorVisible textCompareEditorActive activeEditor=workbench.editors.textDiffEditor editorIsOpen`,
    ['DiffEditor', 'Comparison', ...editor], ['text', 'suggestions']),
  place('a comparison of many files', `${text} isInDiffEditor activeEditor=multiDiffEditor editorIsOpen`, ['MultiDiff', ...editor], ['text']),
  place('the merge editor', `${text} isMergeEditor activeEditor=mergeEditor editorIsOpen`, ['MergeEditor', ...editor], ['text', 'suggestions']),
  place('the find widget', `${box} findWidgetVisible findInputFocussed editorFocus ${file}`, ['EditorFind', 'Input'], ['find', 'find box']),
  place('the replace box', `${box} findWidgetVisible replaceInputFocussed editorFocus ${file}`, ['EditorFind', 'Input'], ['find', 'replace box']),
  place('a hover', `editorHoverFocused editorHoverVisible editorFocus ${file}`, ['Hover'], ['hover']),
  place('the rename box', `${box} renameInputVisible renameInputFocused editorFocus ${file}`, ['Input'], ['rename']),
  place('the list of a peek', `${list} referenceSearchVisible referenceSearchTreeFocused inReferenceSearchEditor=false editorFocus ${file}`, ['Peek'], ['peek', ...lists]),
  place('the text of a peek', `${text} referenceSearchVisible inReferenceSearchEditor isInEmbeddedEditor ${file}`, ['Peek', ...editor], ['peek', 'text']),
  place('the list of code actions', `codeActionMenuVisible ${file}`, ['ActionList'], ['code actions']),
  place('a comment box', `${text} commentEditorFocused commentFocused commentWidgetVisible ${file}`, ['CommentWidget', ...editor], ['text']),
  place('the breakpoint box', `${text} breakpointWidgetVisible inBreakpointWidget ${file}`, ['BreakpointWidget', 'Input'], ['breakpoint editor', 'text']),
  place('a change below a line', `${text} dirtyDiffVisible quickDiffDecorationCount=1 isEmbeddedDiffEditor ${file}`, ['QuickDiff', 'Input'], ['change of a line', 'text']),
  place('a test message', `${text} testing.isInPeek testing.isPeekVisible isInEmbeddedEditor ${file}`, ['TestPeek', ...editor], ['text']),

  place('a cell in the list', `notebookEditorFocused notebookCellListFocused notebookCellFocused activeEditor=workbench.editor.notebook editorIsOpen`, ['Notebook', 'NotebookList'], ['notebook']),
  place('the text of a cell', `${text} notebookEditorFocused notebookCellEditorFocused notebookCellFocused activeEditor=workbench.editor.notebook editorIsOpen`, ['Notebook', 'Input'], ['notebook', 'text', 'suggestions']),
  place('the output of a cell', `notebookEditorFocused notebookOutputFocused notebookCellFocused activeEditor=workbench.editor.notebook editorIsOpen`, ['Notebook', 'NotebookOutput'], ['notebook']),
  place('find in a notebook', `${box} notebookEditorFocused notebookFindWidgetFocused activeEditor=workbench.editor.notebook editorIsOpen`, ['Notebook', 'NotebookFind', 'Input'], ['notebook']),
  place('the interactive window', `${text} isCompositeNotebook activeEditor=workbench.editor.interactive editorIsOpen`, ['Notebook', 'Input'], ['notebook', 'text', 'suggestions']),
  place('a REPL', `${text} isCompositeNotebook activeEditor=workbench.editor.repl editorIsOpen`, ['Notebook', 'Repls', 'Input'], ['notebook', 'text', 'suggestions']),

  place('a cell of the interactive window', `notebookEditorFocused notebookCellListFocused notebookCellFocused isCompositeNotebook activeEditor=workbench.editor.interactive editorIsOpen`, ['Notebook', 'NotebookList'], ['notebook']),
  place('a comparison of notebooks', 'activeEditor=workbench.editor.notebookTextDiffEditor editorIsOpen', ['NotebookComparison'], []),

  place('the explorer', `${list} filesExplorerFocus explorerViewletFocus explorerViewletVisible foldersViewVisible sideBarFocus sideBarVisible focusedView=workbench.explorer.fileView`, ['FocusedView', 'Explorer'], lists),
  place('open editors', `${list} openEditorsFocus explorerViewletFocus explorerViewletVisible sideBarFocus sideBarVisible focusedView=workbench.explorer.openEditorsView`, ['FocusedView'], lists),
  place('the outline', `${list} sideBarFocus sideBarVisible explorerViewletVisible focusedView=outline`, ['FocusedView', 'Outline'], lists),
  place('the timeline', `${list} sideBarFocus sideBarVisible explorerViewletVisible focusedView=timeline`, ['FocusedView'], lists),
  place('the search box', `${box} searchViewletFocus searchViewletVisible searchInputBoxFocus inputBoxFocus historyNavigationWidgetFocus sideBarFocus sideBarVisible focusedView=workbench.view.search`, ['FocusedView', 'SearchSidebar', 'Input']),
  place('the replace box of the search', `${box} searchViewletFocus searchViewletVisible replaceInputBoxFocus inputBoxFocus historyNavigationWidgetFocus sideBarFocus sideBarVisible focusedView=workbench.view.search`, ['FocusedView', 'SearchSidebar', 'Input']),
  place('a file with results', `${list} searchViewletFocus searchViewletVisible fileMatchFocus fileMatchOrFolderMatchFocus fileMatchOrFolderMatchWithResourceFocus fileMatchOrMatchFocus hasSearchResult sideBarFocus sideBarVisible focusedView=workbench.view.search`, ['FocusedView', 'SearchSidebar', 'SearchResults'], lists),
  place('a search result', `${list} searchViewletFocus searchViewletVisible matchFocus fileMatchOrMatchFocus hasSearchResult sideBarFocus sideBarVisible focusedView=workbench.view.search`, ['FocusedView', 'SearchSidebar', 'SearchResults'], lists),
  place('the search editor', `${text} inSearchEditor activeEditor=workbench.editor.searchEditor editorIsOpen`, ['SearchEditor', ...editor], ['text']),
  place('the box of the search editor', `${box} inSearchEditor inputBoxFocus searchInputBoxFocus activeEditor=workbench.editor.searchEditor editorIsOpen`, ['SearchEditor', 'Input']),
  place('the message of Source Control', `${text} scmRepository sideBarFocus sideBarVisible focusedView=workbench.scm`, ['FocusedView', 'ScmInput', 'Input'], ['text', 'suggestions']),
  place('the changes of Source Control', `${list} sideBarFocus sideBarVisible focusedView=workbench.scm`, ['FocusedView', 'ScmChanges'], lists),
  place('the graph of Source Control', `${list} sideBarFocus sideBarVisible focusedView=workbench.scm.history`, ['FocusedView', 'ScmGraph'], lists),
  place('the search of the Extensions view', `${text} sideBarFocus sideBarVisible focusedView=workbench.views.extensions.installed extensionsSearchFocus`, ['FocusedView', 'Input']),
  place('the list of extensions', `${list} sideBarFocus sideBarVisible focusedView=workbench.views.extensions.installed`, ['FocusedView'], lists),
  place('the tree of an extension', `${list} sideBarFocus sideBarVisible focusedView=test.tree`, ['FocusedView'], lists),
  place('the test explorer', `${list} sideBarFocus sideBarVisible focusedView=workbench.view.testing`, ['FocusedView'], lists),
  place('calls', `${list} callHierarchyVisible editorFocus ${file}`, ['Hierarchy'], lists),
  place('types', `${list} typeHierarchyVisible editorFocus ${file}`, ['Hierarchy'], lists),

  place('a terminal', 'terminalFocus terminalFocusInAny terminalIsOpen panelFocus panelVisible', ['Terminal'], ['terminal']),
  place('a terminal in an editor', 'terminalFocus terminalFocusInAny terminalIsOpen terminalEditorFocus terminalEditorActive activeEditor=terminalEditor editorIsOpen', ['Terminal'], ['terminal']),
  place('the list of terminals', `${list} terminalTabsFocus terminalFocusInAny terminalIsOpen panelFocus panelVisible`, ['TerminalTabs'], ['list']),
  place('find in a terminal', `${box} terminalFindVisible terminalFindFocused terminalFindInputFocused terminalFocusInAny terminalIsOpen panelFocus panelVisible`, ['TerminalFind', 'Input'], ['terminal find']),
  place('the problems', `${list} problemFocus panelFocus panelVisible focusedView=workbench.panel.markers.view`, ['FocusedView'], lists),
  place('the filter of the problems', `${box} problemsFilterFocus panelFocus panelVisible focusedView=workbench.panel.markers.view`, ['FocusedView', 'Input']),
  place('the comments', `${list} commentsView panelFocus panelVisible focusedView=workbench.panel.comments`, ['FocusedView'], lists),
  place('the filter of the comments', `${box} commentsFilterFocus panelFocus panelVisible focusedView=workbench.panel.comments`, ['FocusedView', 'Input']),
  place('the output', `${text} inOutput panelFocus panelVisible focusedView=workbench.panel.output`, ['FocusedView', ...editor], ['text']),
  place('the filter of the output', `${box} outputFilterFocus panelFocus panelVisible focusedView=workbench.panel.output`, ['FocusedView', 'Input']),
  place('the debug console', `${text} inDebugRepl panelFocus panelVisible focusedView=workbench.panel.repl.view`, ['FocusedView', 'DebugConsole', 'Input'], ['text', 'suggestions']),
  place('the preview of a refactoring', `${list} panelFocus panelVisible refactorPreview.enabled focusedView=refactorPreview`, ['FocusedView'], lists),
  place('the ports', `${list} tunnelViewFocus panelFocus panelVisible focusedView=~remote.forwardedPorts`, ['FocusedView'], lists),

  place('breakpoints', `${list} breakpointsFocused sideBarFocus sideBarVisible focusedView=workbench.debug.breakPointsView`, ['FocusedView', 'Breakpoints'], ['debug views', ...lists]),
  place('variables', `${list} variablesFocused sideBarFocus sideBarVisible focusedView=workbench.debug.variablesView`, ['FocusedView', 'Variables'], ['debug views', ...lists]),
  place('watch', `${list} watchExpressionsFocused sideBarFocus sideBarVisible focusedView=workbench.debug.watchExpressionsView`, ['FocusedView', 'Watch'], ['debug views', ...lists]),
  place('the call stack', `${list} callStackFocused sideBarFocus sideBarVisible focusedView=workbench.debug.callStackView`, ['FocusedView', 'CallStack'], ['debug views', ...lists]),
  place('disassembly', `${list} disassemblyViewFocus activeEditor=workbench.editor.disassemblyView editorIsOpen`, ['Disassembly'], ['list']),

  place('the search of Keyboard Shortcuts', `${box} inKeybindings inKeybindingsSearch activeEditor=workbench.editor.keybindings editorIsOpen`, ['PageKeys', 'Input'], ['page']),
  place('a row of Keyboard Shortcuts', `${list} inKeybindings keybindingFocus activeEditor=workbench.editor.keybindings editorIsOpen`, ['PageKeys'], ['page', 'list']),
  place('a key in Keyboard Shortcuts', `${box} inKeybindings whenFocus activeEditor=workbench.editor.keybindings editorIsOpen`, ['PageKeys', 'Input'], ['page']),
  place('the search of Settings', `${text} inSettingsEditor inSettingsSearch activeEditor=workbench.editor.settings2 editorIsOpen`, ['PageKeys', 'Input'], ['page']),
  place('a setting', `${list} inSettingsEditor settingRowFocus activeEditor=workbench.editor.settings2 editorIsOpen`, ['PageKeys'], ['page', 'list']),
  place('the contents of Settings', `${list} inSettingsEditor settingsTocRowFocus activeEditor=workbench.editor.settings2 editorIsOpen`, ['PageKeys'], ['page', 'list']),
  place('settings.json', `${text} inSettingsJSONEditor ${file}`, editor, ['text', 'suggestions']),
  place('keybindings.json', `${text} ${file}`, ['KeyFile', 'Input'], ['text', 'suggestions']),
  place('the page of an extension', 'activeEditor=workbench.editor.extension editorIsOpen', ['ExtensionEditor'], ['extension page']),
  place('a web page', 'activeEditor=WebviewEditor editorIsOpen webviewFindWidgetEnabled activeWebviewPanelId=test', ['WebviewFind'], ['web page']),
  place('the browser', 'browserFocused activeEditor=workbench.editor.browser editorIsOpen', ['IntegratedBrowser'], ['browser']),
  place('the welcome page', 'inWelcome activeEditor=gettingStartedPage editorIsOpen', ['WelcomePage'], []),
  place('the walkthrough', 'interactivePlaygroundFocus activeEditor=workbench.editor.walkThroughPart editorIsOpen', ['Playground'], []),

  place('a quick list', `${box} inQuickInput inQuickOpen quickInputType=quickPick`, ['QuickInput', 'Input'], ['quick input']),
  place('the accessible view', `${text} accessibleViewIsShown isInEmbeddedEditor`, ['AccessibleView', 'Input'], ['accessible view', 'text']),
  place('the messages', `${list} notificationFocus notificationCenterVisible`, ['Notifications'], ['messages', 'list']),
  place('a message in the corner', `${list} notificationFocus notificationToastsVisible`, ['Notifications'], ['messages', 'list']),
  place('the breadcrumbs', `breadcrumbsActive breadcrumbsVisible breadcrumbsPossible ${file}`, ['Breadcrumbs'], ['breadcrumbs']),
  place('a list below the breadcrumbs', `${list} breadcrumbsActive breadcrumbsVisible breadcrumbsPossible ${file}`, ['Breadcrumbs'], ['breadcrumbs', 'list']),
  place('the status bar', 'statusBarFocused', ['StatusBar'], ['status bar']),
  place('the banner', 'bannerFocused', ['Banner'], ['banner']),
  place('Report Issue', `${box} issueReporterOpen`, ['IssueReporter', 'Input'], []),
];

/** Commands that VS Code registers without a condition, though they do nothing elsewhere. */
export const textOnly = ['undo', 'redo', 'editor.action.selectAll', 'editor.action.clipboardCutAction', 'editor.action.clipboardCopyAction', 'editor.action.clipboardPasteAction'];

const listed = new Set(places.flatMap(({ facts }) => Object.keys(facts)));

/** What a name of VS Code is in a place. `undefined` if it depends on more. */
export function fact(place, name, system) {
  if (name === 'isWindows') return system === 'Windows';
  if (name === 'isMac' || name === 'isMacNative') return system === 'Mac';
  if (name === 'isLinux') return system === 'Linux';
  if (/^(isWeb|isIOS|isSessionsWindow|neverMatch)$/.test(name)) return false;
  // Other parts of the window can be open at the same time.
  if (/Visible$|^(foldersViewVisible|terminalIsOpen|editorIsOpen)$|\.active$/.test(name) && !(name in place.facts)) return undefined;
  if (name in place.facts) return place.facts[name] === 'false' ? false : place.facts[name];
  return listed.has(name) ? false : undefined;
}
