import { basename, dirname, extname } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { ContextKeyExpr } from 'vs/platform/contextkey/common/contextkey.js';
import { containingFolder } from './workspace.mjs';
import { tabResource } from './tabs.mjs';
import { INTERACTIVE_WINDOW_EDITOR_ID, NOTEBOOK_EDITOR_ID } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { codicon, containerPrefix } from './extensions.mjs';
import { nativeCommands } from './native-commands.mjs';
import { cellArguments, cellDependencies, cellRun, cellTables, interactiveMenus, notebookMenus } from './notebook-menus.mjs';
import { resetsContainer } from './view-commands.mjs';
import { allowedEntries } from './menu-proposals.mjs';
import { reviewActions, reviewScope } from './review-menus.mjs';
import { extensionShortcuts } from './extension-shortcuts.mjs';
import { canShare, shareShortcut } from './share.mjs';
import { barMenus, buttonMenus, lineKeys, nestMenus, placeResource, sideKeys } from './editor-menus.mjs';
import { gutterArguments, gutterKeys } from './diff-gutter.mjs';
import { fileUri, isAnyFile, isUntitled, keyOf, resourceOf } from './texts.mjs';
import { openBits } from './open-conditions.mjs';
import { CONTAINER } from './remote/explorer.mjs';
import { remoteEntries, remoteMenu } from './remote/menu.mjs';

const many = value => Array.isArray(value) ? value : value ? [value] : [];

export function compare(a, b) {
  if (a.group !== b.group) {
    if (a.group === 'navigation' || !b.group) return -1;
    if (b.group === 'navigation' || !a.group) return 1;
    return a.group.localeCompare(b.group);
  }
  return a.order - b.order || a.title.localeCompare(b.title);
}

function parseGroup(value) {
  if (typeof value !== 'string') return { group: '', order: 0 };
  // The name of a group can have the sign too, for example `builtin@1`.
  const at = value.lastIndexOf('@');
  return at > 0 ? { group: value.slice(0, at), order: Number(value.slice(at + 1)) || 0 } : { group: value, order: 0 };
}

// VS Code scopes the editor title context menu to the clicked tab. In its
// terminology "not preview" means kept and "pinned" means sticky.
const fileEditor = 'workbench.editors.files.textFileEditor', textEditor = 'workbench.editors.textResourceEditor';
function tabKeys(tab, resource) {
  const text = ['text', 'virtual', 'diff'].includes(tab.kind);
  const diff = tab.kind === 'diff';
  const readonly = diff && !tab.view || (tab.kind === 'virtual' && !tab.writable);
  const editorId = text ? 'default' : tab.viewType ?? '';
  return {
    editorTitleContextEditorId: editorId,
    activeEditorIsNotPreview: !tab.preview, activeEditorIsPinned: tab.pinned,
    activeEditorIsFirstInGroup: tab.editorIndex === 0,
    activeEditorIsLastInGroup: tab.editorIndex + 1 === tab.groupSize,
    activeEditorIsDirty: tab.dirty, activeEditorIsUntitled: resource?.scheme === 'untitled',
    editorReadonly: readonly, activeEditorIsReadonly: readonly, activeEditorCannotClose: false,
    activeEditorGroupEmpty: false, activeEditorGroupLocked: tab.groupLocked === true,
    activeEditorGroupIndex: tab.groupId, activeEditorGroupLast: tab.groupId === tab.groupCount,
    multipleEditorGroups: tab.groupCount > 1, multipleEditorsSelectedInGroup: tab.chosen > 1, twoEditorsSelectedInGroup: tab.chosen === 2,
    SelectedEditorsInGroupFileOrUntitledResourceContextKey: tab.chosenFiles === true,
    editorIsOpen: true, editorHasSelection: tab.hasSelection === true,
    editorHasMultipleSelections: tab.multipleSelections === true, editorLangId: tab.languageId,
    activeEditor: diff ? 'workbench.editors.textDiffEditor' : tab.merge ? 'mergeEditor' : tab.kind === 'text' ? fileEditor : text ? textEditor
      : ['webview', 'custom'].includes(tab.kind) ? 'WebviewEditor'
        : tab.kind === 'notebookDiff' ? 'workbench.editor.notebookTextDiffEditor'
          : tab.kind === 'searchEditor' ? 'workbench.editor.searchEditor' : tab.kind === 'changes' ? 'multiDiffEditor'
            : tab.kind === 'notebook' ? tab.inputUri ? INTERACTIVE_WINDOW_EDITOR_ID : NOTEBOOK_EDITOR_ID : tab.viewType,
    notebookType: tab.kind === 'notebook' ? tab.viewType : undefined,
    isInDiffEditor: diff, textCompareEditorActive: diff, textCompareEditorVisible: diff,
  };
}

const lineMenu = 'editor/lineNumber/context', kernelSources = 'notebook/kernelSource';
const tabMenu = list => list ? 'openEditors/context' : 'editor/title/context';

// Buttons have the short name of a command, and menus the whole one.
const bars = ['view/title', 'scm/title', 'testing/message/content', 'mergeEditor/result/title'];

function enabledCommand(items, id, mask = 0xffffffff) {
  return items.some(item => (item.visible & mask) && (item.children
    ? enabledCommand(item.children, id, mask) : [item, item.alt].some(entry => entry?.id === id && (entry.enabled & mask))));
}

/** Conditions in the header of the editor above the others. */
const inExplorer = { explorerViewletFocus: true, filesExplorerFocus: true, explorerViewletVisible: true, listFocus: true };
const inModal = { editorPartModal: true, editorPartModalVisible: true };
// The buttons of a list of changes are outside of its editors.
const aroundList = { editorLangId: '', ...Object.fromEntries(['editorFocus', 'editorTextFocus', 'textInputFocus', 'editorHasSelection',
  'editorHasMultipleSelections', 'isInDiffEditor', 'inDiffEditor', 'isInDiffLeftEditor', 'isInDiffRightEditor'].map(key => [key, false])) };

function setting(configuration, key, language, folder) {
  for (const layer of [configuration.policy, folder, configuration.workspace, configuration.userLocal, configuration.defaults]) {
    if (!layer) continue;
    const value = (language ? layer.override(language) : layer).getValue(key);
    if (value !== undefined) return value;
  }
}

export function createMenus({ contributedCommands, init, workspace = init.workspace, mode = { trusted: true }, configuration, send, activeDocument, activeNotebook, activePanel, activeTab = () => undefined, activeDiff = () => undefined, views, containers, remotes, welcome = [], viewActions, scmChanged, treeChanged, timelineChanged, toolsChanged, commentsChanged, guidesChanged, placesChanged }) {
  const custom = new Map();
  let taskContext, workbenchContext;
  let terminalProcessSupported = false;
  let debug = { inDebugMode: false, debugState: 'inactive', stepBackSupported: false, debugType: undefined };
  const expressions = new Map();
  const commands = new Map(contributedCommands.map(c => [c.id, c.title]));
  const enablement = new Map(contributedCommands.filter(c => c.enablement).map(c => [c.id, c.enablement]));
  const menus = new Map();
  const labels = new Map();
  function collect() {
    menus.clear();
    labels.clear();
    for (const extension of init.extensions.allExtensions) {
      const { contributes = {} } = extension;
      for (const cmd of many(contributes.commands)) enablement.set(cmd.command, cmd.enablement);
      for (const entry of many(contributes.submenus)) {
        const label = entry.label?.value ?? entry.label;
        if (typeof label === 'string') labels.set(entry.id, { title: label, ...codicon(entry.icon) });
      }
      for (const [name, entries] of Object.entries(contributes.menus ?? {})) {
        const allowed = allowedEntries(name, many(entries), extension);
        if (!allowed.length) continue;
        if (!menus.has(name)) menus.set(name, []);
        menus.get(name).push(...allowed);
      }
    }
    nestMenus(menus, labels);
  }
  collect();
  let shareProviderCount = 0, asksForFormatters;
  enablement.set('workbench.action.share', 'shareProviderCount > 0');
  enablement.set('testing.configureProfile', 'testing.hasConfigurableProfile');
  enablement.set('testing.selectDefaultTestProfiles', 'testing.hasNonDefaultProfile');
  function expression(raw) {
    if (typeof raw !== 'string' || !raw) return;
    if (!expressions.has(raw)) expressions.set(raw, ContextKeyExpr.deserialize(raw));
    return expressions.get(raw);
  }
  // Undefined if there is no condition, and null if one of them is broken.
  function shortcutCondition({ id, when }) {
    const parts = [when, enablement.get(id)].filter(raw => raw != null && raw !== '');
    return parts.every(expression) ? ContextKeyExpr.and(...parts.map(expression)) : null;
  }
  const { allExtensions } = init.extensions;
  const shortcuts = () => extensionShortcuts(canShare(allExtensions) ? [shareShortcut, ...allExtensions] : allExtensions, shortcutCondition);
  const keysOfCells = () => Object.fromEntries([notebookMenus.cell, interactiveMenus.cell, cellRun].map(name =>
    [name, cellDependencies(menus, enablement, expression, name)]));
  let bindings = shortcuts(), cellKeys = keysOfCells();
  const runKeys = book => book.menus.cell === notebookMenus.cell ? cellKeys[cellRun] : undefined;
  // What only the window knows. It hears which names matter here, and sends
  // their values when they change. Keys are different, see open-conditions.mjs.
  const given = new Map();
  // The conditions of the user's own shortcuts. The window decides more of
  // them, because it also has editors that are unknown here.
  let userRules = [];
  const mine = new Set(['resource', 'resourcePath', 'resourceFilename', 'resourceDirname', 'isFileSystemResource',
    'workbenchState', 'workspaceFolderCount', 'isWorkspaceTrusted', 'debugType', 'notebookKernel', 'notebookKernelCount',
    'notebookKernelSourceCount', 'notebookMissingKernelExtension', 'notebookCellResource', 'kernelHasVariableProvider']);
  const loose = new Set(['activeEditor', 'editorIsOpen', 'notebookCellListFocused', 'notebookOutputFocused', 'notebookCellEditorFocused']);
  /** The names in a condition that only the window can know. */
  const unknown = raw => (expression(raw)?.keys() ?? []).filter(key => !key.startsWith('config.') && key !== 'shareProviderCount' && !names.includes(key));
  function asked() {
    const found = new Set();
    const add = raw => { for (const key of unknown(raw)) found.add(key); };
    for (const entries of menus.values()) for (const entry of entries) add(entry?.when);
    for (const raw of enablement.values()) add(raw);
    for (const { when, containerWhen } of views.values()) { add(when); add(containerWhen); }
    for (const { when, enablement } of welcome) { add(when); add(enablement); }
    for (const { contributes } of init.extensions.allExtensions) for (const editor of [contributes?.customEditors ?? []].flat()) add(editor?.when);
    return [...found].sort();
  }
  let hasAsked = false, isAnswered = false, last, publishedViews, publishedWelcome = '[]', currentTitle = [], currentModal = [], notebook, generation = 0, names = [];
  const visibleViews = new Set();
  const notebookKey = book => book && JSON.stringify([book.id, book.keys, (cellKeys[book.menus.cell] ?? runKeys(book)) && book.cellRevision]);
  const active = (book = activeNotebook()) => {
    const panel = book ? undefined : activePanel();
    const doc = book || panel ? undefined : activeDocument();
    const untitled = isUntitled(doc?.path);
    const tab = book || panel ? undefined : activeTab();
    const list = tab?.kind === 'changes' ? tab : undefined;
    return {
      // The tab of a list has an address, and the text inside is a file. A
      // merge stands for its result.
      list: list?.address, pageUri: list ? tabResource(list).toString() : tab?.merge?.at(-1), merge: !!tab?.merge, mergeLanguage: tab?.merge && tab.languageId,
      panel: panel?.id, webviewId: panel?.viewType, custom: panel?.path, customLanguage: panel?.languageId,
      book: book?.uri.toString(), file: untitled ? undefined : doc?.path, editorLanguage: doc?.languageId, diffUri: book || panel ? undefined : activeDiff()?.modified,
      virtualUri: untitled ? doc.path : doc?.uri?.toString(), writable: doc?.readonly ? false : untitled || doc?.writable, notebook: notebookKey(book),
      types: tab?.kind === 'diff' && !!tab.view,
    };
  };
  const changed = state => !last || Object.keys(state).some(key => state[key] !== last[key]);

  let groupTabs = [], groups = [], placed = [];

  function refresh(explorer, scope, tab, name) {
    const book = activeNotebook();
    const state = active(book);
    const sameBook = book && last?.notebook === state.notebook;
    const { file, editorLanguage, diffUri, virtualUri, writable, list, merge, types } = state;
    // People can type in a comparison that has an editor inside.
    const readonly = !!diffUri && !types || !!virtualUri && !writable || writable === false;
    const diff = diffUri ? URI.parse(diffUri, true) : undefined;
    const provider = book?.uri ?? diff ?? (virtualUri ? URI.parse(virtualUri, true) : undefined);
    const editorPath = book?.uri.fsPath ?? provider?.path ?? file;
    const page = explorer ? undefined : state.pageUri ? URI.parse(state.pageUri, true) : !editorPath && state.custom ? resourceOf(state.custom) : undefined;
    const activePath = explorer?.path ?? editorPath ?? page?.fsPath;
    const resource = scope?.resource ?? (tab ? tabResource(tab) : !explorer && (list || merge ? page : provider ?? page) || activePath && fileUri(activePath));
    const path = tab || scope?.resource || page ? resource?.fsPath : activePath;
    const language = tab ? tab.languageId : explorer ? explorer.languageId : state.mergeLanguage ?? editorLanguage ?? state.customLanguage;
    const compares = !!(diff || list);
    const folder = resource && isAnyFile(keyOf(resource)) && configuration.folders.length
      ? containingFolder(workspace.folders, keyOf(resource)) : undefined;
    const folderSettings = folder && configuration.folders[folder.index]?.[1];
    if (!explorer && !scope && !tab) last = state;
    const masks = new Map();
    // Precompute the small set of local editor states. GPUI can then handle
    // selection changes, dirty buffers and focus synchronously on keydown or
    // right click, while Code - OSS parses and evaluates the real when clauses.
    const contexts = Array.from({ length: scope?.review ? 2 : scope || tab ? 1 : 32 }, (_, index) => {
      const i = scope?.review ? 0 : index;
      const focus = scope || tab ? 3 : (i >> 2) & 3;
      const editor = !explorer && !book && !!(compares || merge || editorPath) && focus === 0;
      const dirty = !readonly && !!editorPath && !!(i & 2);
      const values = {
        ...debug, ...taskContext, terminalProcessSupported,
        editorFocus: editor, editorTextFocus: editor, textInputFocus: editor || focus === 1,
        inputFocus: editor || focus === 1, terminalFocus: focus === 2,
        editorHasSelection: !book && !!(list || merge || editorPath) && !!(i & 1),
        // A comparison has one selection. There the bit says that the cursor is in the original side.
        editorHasMultipleSelections: !book && !compares && !!editorPath && !!(i & 16),
        isInDiffLeftEditor: compares && editor && !!(i & 16), isInDiffRightEditor: compares && editor && !(i & 16),
        editorReadonly: readonly, editorLangId: editorLanguage, resourceLangId: language,
        isInDiffEditor: compares, inDiffEditor: compares, inMultiDiffEditor: !!list, textCompareEditorVisible: !!diff, textCompareEditorActive: !!diff,
        resourceScheme: resource?.scheme, resourcePath: path, resourceFilename: path && basename(path),
        resourceExtname: path && extname(path), resourceDirname: path && dirname(path),
        resource: resource?.toString(), isFileSystemResource: resource?.scheme === 'file',
        webviewId: state.webviewId,
        activeWebviewPanelId: state.custom ? '' : state.webviewId ?? '', activeCustomEditorId: state.custom ? state.webviewId : '',
        activeEditor: state.panel ? 'WebviewEditor' : list ? 'multiDiffEditor' : merge ? 'mergeEditor' : diff ? 'workbench.editors.textDiffEditor' : provider ? textEditor : editorPath && fileEditor,
        activeEditorIsDirty: dirty, activeEditorIsReadonly: readonly, activeEditorIsUntitled: provider?.scheme === 'untitled',
        editorIsOpen: !!(state.panel || list || merge || diff || editorPath),
        ...explorer && inExplorer,
        explorerResourceIsFolder: !!explorer?.folder, explorerResourceIsRoot: !!explorer?.root,
        explorerResourceReadonly: false, explorerResourceIsCut: false,
        selectedRemoteInExplorer: remotes?.key() ?? '',
        workspaceFolderCount: workspace.folders.length, isWorkspaceTrusted: mode.trusted || !!mode.granted,
        workbenchState: workspace.configuration || workspace.folders.length > 1 ? 'workspace'
          : workspace.folders.length ? 'folder' : 'empty',
      };
      if (!explorer && !scope && !tab && !index) names = Object.keys(values);
      if (tab) Object.assign(values, tabKeys(tab, resource));
      else if (book) {
        // The keyboard is in the text of a cell, or in the list of cells.
        const writes = !explorer && focus === 0;
        Object.assign(values, book.keys, { notebookCellListFocused: true, notebookOutputFocused: false,
          notebookCellEditorFocused: writes && book.keys.notebookCellFocused,
          editorFocus: writes, editorTextFocus: writes, textInputFocus: writes || focus === 1, inputFocus: writes || focus === 1,
          editorHasSelection: writes && !!(i & 1), editorHasMultipleSelections: writes && !!(i & 16) });
        if (explorer || focus === 1 || focus === 2) {
          values.notebookEditorFocused = values.notebookCellListFocused = values.notebookCellFocused = values.notebookCellEditorFocused = false;
        }
      }
      return {
        values,
        known: key => Object.hasOwn(values, key) && !loose.has(key) || key === 'shareProviderCount' || key.startsWith('config.') || custom.has(key),
        getValue(key) {
          if (scope?.review && key === 'commentIsEmpty') return index === 0;
          if (scope && Object.hasOwn(scope.values, key)) return scope.values[key];
          if (Object.hasOwn(values, key)) return values[key];
          if (key === 'shareProviderCount') return shareProviderCount;
          if (key.startsWith('config.')) return setting(configuration, key.slice(7), language, folderSettings);
          return custom.has(key) ? custom.get(key) : given.get(key);
        },
      };
    });
    function mask(raw, viewId, own) {
      if (raw == null || raw === '') return 0xffffffff;
      if (typeof raw !== 'string') return 0;
      const shared = !viewId && !own;
      if (shared && masks.has(raw)) return masks.get(raw);
      const expr = expression(raw);
      let result = 0;
      if (expr) {
        for (const [i, context] of contexts.entries()) {
          const scoped = shared ? context
            : { getValue: key => key === 'view' && viewId ? viewId : own?.[key] ?? context.getValue(key) };
          if (expr.evaluate(scoped)) result |= 1 << i;
        }
      }
      // JS bitwise operators produce signed integers. The upper 16 bits
      // describe the same focus states when secondary cursors exist.
      result >>>= 0;
      if (shared) masks.set(raw, result);
      return result;
    }
    const refused = id => id === 'workbench.action.share' && setting(configuration, 'workbench.experimental.share.enabled') === false;
    const enabled = id => refused(id) ? 0 : mask(enablement.get(id));
    if (book) {
      const sources = many(menus.get(kernelSources)).filter(entry => commands.has(entry?.command) && mask(entry.when) & 1);
      for (const { values } of contexts) values.notebookKernelSourceCount = sources.length;
      masks.clear();
    }
    function build(name, parents = [], evaluate = mask) {
      const title = ['editor/title', 'modalEditor/editorTitle', 'file/newFile', ...buttonMenus, ...Object.values(notebookMenus), ...Object.values(interactiveMenus)].includes(parents[0] ?? name);
      if (parents.includes(name) || parents.length >= 8) return [];
      const short = title || bars.includes(parents[0] ?? name);
      const shown = id => {
        const { title: brief, name: full, category, ...icon } = viewActions.get(id) ?? {};
        return { title: (short ? brief : full) ?? commands.get(id), ...(scope || title) && icon };
      };
      const items = [];
      for (const entry of menus.get(name) ?? []) {
        if (!entry) continue;
        const visible = evaluate(entry.when);
        if (!visible) continue;
        const order = parseGroup(entry.group);
        if (entry.submenu && labels.has(entry.submenu)) {
          const children = build(entry.submenu, [...parents, name], evaluate);
          const label = labels.get(entry.submenu);
          if (children.length) items.push({ ...(title ? label : { title: label.title }), visible, children, split: entry.split, ...order });
        } else if (commands.has(entry.command)) {
          const id = entry.command;
          const other = commands.has(entry.alt) && entry.alt;
          const alt = other ? { id: other, ...shown(other), visible, enabled: evaluate(enablement.get(other)), group: '' } : undefined;
          items.push({ id, ...shown(id), visible, enabled: evaluate(enablement.get(id)), alt, ...order });
        }
      }
      return items.sort(compare);
    }
    if (tab) return build(name);
    if (scope?.review) return reviewActions(scope, build);
    if (scope) return build(scope.name);
    if (explorer) {
      send({ type: 'explorerMenu', id: explorer.id, items: build('explorer/context') });
      return;
    }
    // The choice decides about other views, so everything starts again.
    if (remotes?.settle(raw => mask(raw))) return refresh();
    workbenchContext = contexts[0];
    if (!hasAsked) {
      hasAsked = true;
      send({ type: 'conditionNames', names: asked() });
    }
    toolsChanged?.(contexts[0], configuration.policy);
    scmChanged?.();
    const palette = Object.create(null);
    const rules = menus.get('commandPalette') ?? [];
    for (const id of commands.keys()) {
      const entries = rules.filter(entry => entry?.command === id);
      const visible = entries.length ? entries.reduce((m, entry) => m | mask(entry.when), 0) : 0xffffffff;
      palette[id] = (visible & enabled(id)) >>> 0;
    }
    const secondary = [], primary = [], panel = [];
    const places = new Map(containers.map(({ id }) => [id, 0]));
    visibleViews.clear();
    for (const [id, view] of views) {
      const { viewId, title, extensionId, place, context, art, collapsed, hidden, size, fixed, help } = view;
      const entry = { viewId, title, extensionId, container: place, context, art, collapsed, hidden, size, fixed, help };
      const visible = mask(view.containerWhen) & mask(view.when);
      palette[id] = (palette[id] & visible) >>> 0;
      if (!visible || remotes?.hides(view)) continue;
      if (places.has(place)) places.set(place, places.get(place) | visible);
      visibleViews.add(view);
      // Native placement can differ from the manifest without changing
      // the provider or the context keys controlling view availability.
      const bucket = view.secondary ? secondary : view.below ? panel : primary;
      if (view.tree) {
        bucket.push({ ...entry, tree: true });
        continue;
      }
      const actions = (menus.get('view/title') ?? [])
        .filter(entry => entry?.command && commands.has(entry.command) && parseGroup(entry.group).group === 'navigation'
          && (mask(entry.when, viewId) & mask(enablement.get(entry.command), viewId) & visible))
        .map(entry => ({ id: entry.command, title: commands.get(entry.command),
          ...viewActions.get(entry.command), ...parseGroup(entry.group) }))
        .sort(compare).map(({ id, title, icon, iconId }) => ({ id, title, icon, iconId }));
      bucket.push({ ...entry, actions: actions.length ? actions : undefined });
    }
    for (const [id, visible] of places) palette[id] = (palette[id] & visible) >>> 0;
    treeChanged?.();
    timelineChanged?.();
    commentsChanged?.();
    guidesChanged?.();
    placesChanged?.();
    const told = remotes?.told(containers) ?? containers;
    const serialized = JSON.stringify([secondary, primary, panel, told]);
    if (publishedViews !== serialized) {
      publishedViews = serialized;
      const declared = Array.from(views.values(), view => view.viewId);
      send({ type: 'secondaryViews', views: secondary, primary, panel, declared, containers: told });
    }
    const contents = welcome.filter(({ view, when }) => mask(when, view)).map(({ view, group, order, lines, enablement }) =>
      ({ view, group, order, lines, enabled: !!mask(enablement, view) }));
    if (publishedWelcome !== (publishedWelcome = JSON.stringify(contents))) send({ type: 'viewsWelcome', items: contents });
    currentTitle = build('editor/title', [], list ? raw => mask(raw, undefined, aroundList) : mask);
    currentModal = build('modalEditor/editorTitle', [], raw => mask(raw, undefined, inModal));
    if (book) {
      const items = build(book.menus.toolbar);
      // Reuse the active notebook context. Running refresh for each cell
      // would scan the whole notebook again for every row.
      const table = (name, keys) => cellTables(book, keys, values => {
        const context = { getValue: key => Object.hasOwn(values, key) ? values[key] : contexts[0].getValue(key) };
        return build(name, [], raw => raw == null || raw === '' || expression(raw)?.evaluate(context) ? 1 : 0);
      });
      const cells = table(book.menus.cell, cellKeys[book.menus.cell]), runs = table(cellRun, runKeys(book));
      // An unrelated setContext during lazy activation must not cancel a click.
      if (!sameBook || JSON.stringify(items) !== JSON.stringify(notebook.items)
          || JSON.stringify([cells, runs]) !== JSON.stringify([notebook.cells, notebook.runs])) {
        notebook = { id: book.id, token: ++generation, items, cells, runs };
      }
    } else notebook = undefined;
    groups = groupTabs.map(tab => ({ tab: tab.id, items: refresh(undefined, undefined, tab, 'editor/title') }));
    const own = contexts.map(({ getValue }) => ({ getValue, known: key => mine.has(key) || key.startsWith('config.') || custom.has(key) }));
    const answers = userRules.filter(text => expression(text)).map(text => [text, openBits(expression(text), own)]);
    send({
      type: 'menus', rules: answers.length ? Object.fromEntries(answers) : undefined, notebook, groups, lines: menus.has(lineMenu), shares: shareProviderCount > 0,
      bar: Object.fromEntries(Object.entries(barMenus).map(([key, name]) => [key, build(name)])), fills: buttonMenus.filter(name => menus.has(name)),
      places: placed.map(place => ({ key: place.key, items: placeItems(place) })), panel: state.panel, tab: menus.has('editor/title/context'), openEditors: menus.has('openEditors/context'), explorer: menus.has('explorer/context'), path: provider || page || state.custom ? undefined : path,
      // A comparison stands for the text in its editor.
      virtualUri: list ?? diffUri ? undefined : virtualUri, diffUri: list ?? diffUri, palette, editor: build('editor/context'), remote: remoteEntries(build(remoteMenu), commands, viewActions), title: currentTitle, modal: currentModal, create: build('file/newFile'),
      bindings: bindings.map(binding => {
        const { id, when, removes } = binding, condition = shortcutCondition(removes ? { when } : binding);
        return { ...binding, when: typeof when === 'string' ? when : undefined,
          ...condition === null || refused(id) ? { enabled: 0 } : openBits(condition, contexts) };
      }),
    });
  }

  const lineItems = (tab, line) => refresh(undefined, { name: lineMenu, values: lineKeys(line) }, tab, lineMenu);
  function placeItems({ name, tab, uri, side, focused = false, gutter }) {
    const values = { editorFocus: focused, editorTextFocus: focused, ...sideKeys(side), ...gutter && gutterKeys(gutter) };
    return buttonMenus.includes(name) ? refresh(undefined, { name, values, resource: uri && URI.parse(uri, true) }, tab, name) : [];
  }

  function currentNotebook({ id, token }) {
    const book = activeNotebook();
    if (book && notebook && id === book.id && id === notebook.id && token === notebook.token
        && last?.notebook === notebookKey(book)) return book;
  }

  return {
    /** The conditions that are known here, and those that extensions made. */
    contextKeys: () => [...names, ...Object.keys(inExplorer), ...custom.keys()],
    findView(id) {
      if (views.has(id)) {
        const view = views.get(id);
        if (!visibleViews.has(view)) throw new Error('View is unavailable: ' + view.viewId);
        return view;
      }
    },
    /** Commands that VS Code adds for each view. An extension's own come first. */
    findViewCommand(id) {
      const dot = id.lastIndexOf('.'), op = id.slice(dot + 1);
      const view = views.get(id.slice(0, dot) + '.focus');
      if (!view || commands.has(id)) return;
      if (['open', 'toggleVisibility', 'removeView', 'resetViewLocation'].includes(op)) return { view, op };
    },
    /** The first view of the container that a command opens. */
    findContainer(id) {
      if (id === CONTAINER) {
        const view = [...visibleViews].find(view => view.place === id);
        if (!view) throw new Error('View container is unavailable: ' + id);
        return view;
      }
      if (!id.startsWith(containerPrefix) || nativeCommands.has(id) || resetsContainer(id)) return;
      const view = [...visibleViews].find(view => containerPrefix + view.container === id);
      if (!view) throw new Error('View container is unavailable: ' + id);
      return view;
    },
    refresh: () => refresh(),
    explorer: event => refresh(event),
    tab({ id, tab, list }) {
      send({ type: 'tabMenu', id, items: refresh(undefined, undefined, tab, tabMenu(list)) });
    },
    /** The editors of the groups that don't have the keyboard. */
    setGroups(tabs) {
      groupTabs = tabs;
      if (workbenchContext) refresh();
    },
    line({ id, tab, line }) { send({ type: 'lineMenu', id, items: lineItems(tab, line) }); },
    lineArguments({ tab, line, command }) {
      if (enabledCommand(lineItems(tab, line), command)) return [{ lineNumber: line, uri: tabResource(tab) }];
    },
    /** What is on the screen of the menus with buttons. */
    setPlaces(list) {
      placed = list;
      if (workbenchContext) refresh();
    },
    placeArguments({ place, command, change }) {
      if (!enabledCommand(placeItems(place), command)) return;
      if (place.gutter) return change ? gutterArguments(place.gutter, change) : undefined;
      return [placeResource(place)];
    },
    groupArguments({ tab, command }) {
      if (!enabledCommand(refresh(undefined, undefined, tab, 'editor/title'), command)) return;
      return [tabResource(tab), { groupId: tab.groupId }];
    },
    notebookCellArguments(event) {
      const book = currentNotebook(event);
      if (book) return cellArguments(book, notebook, event, enabledCommand);
    },
    notebookArguments(event) {
      const book = currentNotebook(event);
      if (!book || !enabledCommand(notebook.items, event.command, 1)) return;
      // NotebookEditorToolbar passes its UI context. NotebookEditorWidget's
      // toJSON serializes only the URI of the notebook in that editor.
      return [{ ui: true, notebookEditor: { notebookUri: book.uri }, source: 'notebookToolbar' }];
    },
    titleArguments({ command, resource, resourceUri, panel, groupId, mask }) {
      // The native editor supplies the current focus/selection bit. Verify
      // the active resource and the whole submenu path again after activation.
      if (!Number.isSafeInteger(groupId) || groupId < 1 || !Number.isInteger(mask)
          || mask < 1 || mask > 0xffffffff || (mask & (mask - 1))) return;
      const state = active();
      if (changed(state) || state.panel !== (panel ?? undefined)) return;
      if (state.panel) {
        if (resource || resourceUri || !enabledCommand([...currentTitle, ...currentModal], command, mask)) return;
        return [state.custom && resourceOf(state.custom), { groupId }];
      }
      if (state.book) {
        const uri = URI.parse(state.book, true);
        if (resourceUri || (resource ?? undefined) !== (isAnyFile(keyOf(uri)) ? keyOf(uri) : undefined)
            || !enabledCommand([...currentTitle, ...currentModal], command, mask)) return;
        return [uri, { groupId }];
      }
      const { file, list, merge, diffUri, virtualUri, pageUri } = state;
      const uri = list ?? diffUri ?? virtualUri;
      if (merge ? resource || resourceUri : uri ? uri !== resourceUri : !file || file !== resource) return;
      if (!enabledCommand([...currentTitle, ...currentModal], command, mask)) return;
      return [pageUri || uri ? URI.parse(pageUri ?? uri, true) : fileUri(file), { groupId }];
    },
    tabArguments({ tab, command, list }) {
      // Native popups can outlive a setContext call, tab move, or a save.
      if (!enabledCommand(refresh(undefined, undefined, tab, tabMenu(list)), command)) return;
      const uri = tabResource(tab);
      const context = { groupId: tab.groupId, editorIndex: tab.editorIndex };
      return uri ? [uri, context] : [context];
    },
    tree(name, values) {
      const view = views.get(values.view + '.focus');
      if (!menus.has(name) || (view && !visibleViews.has(view))) return [];
      return refresh(undefined, { name, values });
    },
    enabledCommand,
    reviewActions(controller, uri, thread, comment) {
      return refresh(undefined, reviewScope(controller, uri, thread, comment));
    },
    /** The names that the entries of a place ask for, or nothing if it has no entries. */
    placeKeys: name => cellDependencies(menus, enablement, expression, name),
    /** There are more extensions, with these commands. */
    add(more) {
      for (const { id, title } of more) commands.set(id, title);
      collect();
      bindings = shortcuts();
      cellKeys = keysOfCells();
      hasAsked = false;
      asksForFormatters = undefined;
      refresh();
    },
    place: (name, values) => menus.has(name) ? refresh(undefined, { name, values }) : [],
    hasTimeline: menus.has('timeline/title') || menus.has('timeline/item/context'),
    /** What a list can offer: the entries that can run now. */
    choices: name => (menus.has(name) ? refresh(undefined, { name, values: {} }) : [])
      .filter(({ id, visible, enabled }) => id && (visible & enabled & 1)),
    category: id => viewActions.get(id)?.category,
    page: (values, own) => [...own, ...(menus.has('webview/context') ? refresh(undefined, { name: 'webview/context', values }) : [])].sort(compare),
    changed() {
      if (changed(active())) refresh();
    },
    setTerminalProcessSupported(supported) {
      if (!supported || terminalProcessSupported) return;
      terminalProcessSupported = true;
      if (workbenchContext) refresh();
    },
    setTaskContext(values) {
      taskContext = values;
      // The extension host announces support in two steps before initial menus.
      if (workbenchContext) refresh();
    },
    taskEnabled(when) {
      return !when || !!(workbenchContext && expression(when)?.evaluate(workbenchContext));
    },
    debugVisualizerEnabled(when, values) {
      return !!expression(when)?.evaluate({
        getValue: key => Object.hasOwn(values, key) ? values[key] : workbenchContext?.getValue(key),
      });
    },
    setDebugContext(debugState, stepBackSupported, debugType) {
      const next = { inDebugMode: debugState !== 'inactive', debugState, stepBackSupported, debugType };
      if (Object.keys(next).every(key => next[key] === debug[key])) return;
      debug = next;
      refresh();
    },
    /** What extensions ask for in their conditions, as far as it has a name. */
    contexts: () => ({ ...workbenchContext?.values, shareProviderCount, ...Object.fromEntries(custom) }),
    setShareProviderCount(count) {
      shareProviderCount = count;
      refresh();
    },
    setTestProfileContexts(values) {
      for (const [key, value] of Object.entries(values)) custom.set('testing.' + key, value);
      refresh();
    },
    // Few extensions ask what can format a file. The others need no new menus
    // when that changes.
    setFormatters(values) {
      for (const [key, value] of Object.entries(values)) custom.set(key, value);
      asksForFormatters ??= init.extensions.allExtensions.some(({ contributes: c }) => c
        && JSON.stringify([c.commands, c.menus, c.keybindings, c.views, c.viewsWelcome]).includes('FormattingProvider'));
      if (asksForFormatters) refresh();
    },
    setMergeEditor(active) {
      if (active === !!custom.get('isMergeEditor')) return;
      custom.set('isMergeEditor', active);
      refresh();
    },
    setRules(list) {
      userRules = list;
      refresh();
    },
    /** Whether the window has yet to say what decides one of these conditions. */
    isWaiting: conditions => !isAnswered && conditions.some(raw => unknown(raw).length),
    /** What the window says about the names that it was asked for. */
    setGiven(values) {
      isAnswered = true;
      given.clear();
      for (const [key, value] of Object.entries(values)) {
        given.set(key, value === 'true' ? true : value === 'false' ? false : /^\d+$/.test(value) ? Number(value) : value);
      }
      refresh();
    },
    setContext(key, value) {
      if (typeof key !== 'string') return;
      if (value == null) custom.delete(key);
      else custom.set(key, value);
      refresh();
    },
  };
}
