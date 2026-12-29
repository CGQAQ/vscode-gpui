import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { homedir } from 'node:os';
import { URI } from 'vs/base/common/uri.js';
import 'vs/base/common/codicons.js';
import { getCodiconFontCharacters } from 'vs/base/common/codiconsUtil.js';
import { ThemeIcon } from 'vs/base/common/themables.js';
import { USUAL_WORD_SEPARATORS } from 'vs/editor/common/core/wordHelper.js';
import { ExtensionIdentifier, UNDEFINED_PUBLISHER } from 'vs/platform/extensions/common/extensions.js';
import { isEngineValid } from 'vs/platform/extensions/common/extensionValidator.js';
import { kindSettings } from './completion-items.mjs';
import { bundleDirectory, hostLanguage, packageMessages, packedMessages } from './localization.mjs';
import { registerModes } from './modes.mjs';
import builtinModes from './languages.json' with { type: 'json' };
import languageDefaults from './language-defaults.json' with { type: 'json' };
import { automation } from './tasks/configuration.mjs';
import { taskDefaults } from './tasks/settings.mjs';
import { identity } from './machine-id.mjs';
import { networkDefaults } from './network.mjs';
import { createSettings } from './settings.mjs';
import { changedDefaults, messageDefaults } from './default-settings.mjs';
import { uselessDebuggers } from './script-debugger.mjs';
import { collectSettings } from './setting-contributions.mjs';
import { settingRegistry } from './setting-scopes.mjs';
import { userTasks } from './standalone-settings.mjs';
import { createStorage, sharedState } from './extension-storage.mjs';
import { addRemoteExplorer, mayHaveViews, remoteCommands, remoteHelp, remoteView } from './remote/explorer.mjs';
import { welcomeContents } from './views-welcome.mjs';
import { consoleForward, environment, isDeveloped } from './development.mjs';
import { walkthroughs } from './walkthroughs.mjs';
import { say } from './words.mjs';
import { hasWorkspace, workspaceLayout } from './workspace.mjs';
import { choose } from './remote/choice.mjs';
import { GIT, runsGit } from './remote/git.mjs';
import { restrict } from './restricted.mjs';
import { waitsForRestart } from './arrivals.mjs';

const many = value => Array.isArray(value) ? value : value ? [value] : [];
const texts = value => many(value).filter(text => typeof text === 'string');
const hash = value => createHash('sha256').update(value).digest('hex');
const read = path => JSON.parse(readFileSync(path, 'utf8').replace(/^\uFEFF/, ''));

// Build one registry after all manifests are validated. References may point
// into another extension or to a declaration later in the same manifest.
const registeredIcons = new Map();
function collectIcons(extensions) {
  registeredIcons.clear();
  const definitions = new Map();
  const builtins = getCodiconFontCharacters();
  for (const { description, rootIndex } of extensions) {
    if (rootIndex < 0) continue;
    const icons = description.contributes?.icons;
    if (!icons || typeof icons !== 'object' || Array.isArray(icons)) continue;
    for (const [id, item] of Object.entries(icons)) {
      if (definitions.size >= 2048) break;
      if (id.length > 128 || !/^[A-Za-z0-9]+(?:-[A-Za-z0-9]+)+$/.test(id) ||
          definitions.has(id) || Object.hasOwn(builtins, id) ||
          typeof item?.description !== 'string' || !item.description.trim()) continue;
      const value = item.default;
      if (typeof value === 'string') {
        if (value.length <= 128) definitions.set(id, { id, alias: value });
      } else if (typeof value?.fontPath === 'string' && value.fontPath.length <= 512 &&
          !/^[\\/]|:|(?:^|[\\/])\.\.(?:[\\/]|$)/.test(value.fontPath) &&
          /\.(?:ttf|otf|woff)$/i.test(value.fontPath) &&
          typeof value.fontCharacter === 'string' && /^(?:\\[0-9a-f]{1,6} ?|.)$/iu.test(value.fontCharacter)) {
        definitions.set(id, { id, root: rootIndex, path: value.fontPath, character: value.fontCharacter });
      }
    }
  }
  const icons = [];
  for (const [id, definition] of definitions) {
    let current = id;
    // Limit cycles and long alias chains. Use a visible fallback while a
    // private font loads or if the native decoder rejects its glyph.
    for (let i = 0; i < 32; i++) {
      const item = definitions.get(current);
      if (item?.alias !== undefined) { current = item.alias; continue; }
      const code = item ? builtins.question : builtins[current];
      if (Number.isInteger(code)) {
        registeredIcons.set(id, code);
        icons.push(definition);
      }
      break;
    }
  }
  // File artwork uses the command's own extension root. The native loader
  // canonicalizes each candidate and performs bounded decoding off the UI thread.
  const titles = new Set(extensions.flatMap(({ description }) =>
    ['editor/title', 'notebook/toolbar', 'notebook/cell/title'].flatMap(name => many(description.contributes?.menus?.[name]).map(item => item?.command))));
  for (const { viewActions, rootIndex } of extensions) {
    if (rootIndex < 0) continue;
    for (const [id, { icon }] of viewActions) {
      if (!titles.has(id) || icons.length >= 2048) continue;
      const light = typeof icon === 'string' ? icon : icon?.light;
      const dark = typeof icon === 'string' ? icon : icon?.dark;
      const valid = path => typeof path === 'string' && path.length <= 512 && /\.(svg|png)$/i.test(path);
      if (valid(light) && valid(dark)) icons.push({ id, root: rootIndex, light, dark });
    }
  }
  return icons;
}

export const containerPrefix = 'workbench.view.extension.';
/** The containers of Code itself that take views of extensions. */
const ownContainers = new Map([
  ['explorer', 'workbench.view.explorer'], ['scm', 'workbench.view.scm'],
  ['debug', 'workbench.view.debug'], ['test', containerPrefix + 'test'],
]);

// Preserve the icon id for product themes, including aliases of the same glyph.
export function codicon(value) {
  const icon = typeof value === 'string' && ThemeIcon.fromString(value);
  if (!icon) return;
  const [iconId, change] = icon.id.split('~');
  const code = getCodiconFontCharacters()[iconId] ?? registeredIcons.get(iconId);
  if (Number.isInteger(code)) return { iconId, icon: String.fromCodePoint(code), ...change === 'spin' && { spin: true } };
}

// Only explicit roots enter this registry. Neither workspace files nor the
// user's VS Code installation can silently opt additional extensions in.
async function loadExtension(root, language, packs) {
  root = realpathSync(root);
  const manifest = read(join(root, 'package.json'));
  manifest.publisher ??= UNDEFINED_PUBLISHER;
  const { publisher, name, version, engines, contributes = {} } = manifest;
  if (![publisher, name].every(part => typeof part === 'string' && /^[\w-]+$/.test(part)) || !version) {
    throw new Error(`Invalid extension manifest in ${root}`);
  }
  const id = publisher + '.' + name;
  if (!engines?.vscode || !isEngineValid(engines.vscode, CODE_OSS_VERSION)) {
    throw new Error(`${id} requires VS Code ${engines?.vscode} (host ${CODE_OSS_VERSION})`);
  }
  const nls = await packageMessages(root, language, packs?.get(id.toLowerCase()));
  const label = value => {
    const text = typeof value === 'string' ? value : value?.value;
    const key = text?.match(/^%(.+)%$/)?.[1];
    return key ? nls[key] ?? text : text;
  };
  const viewActions = new Map();
  const commands = many(contributes.commands).map(({ command, title, shortTitle, category, icon }) => {
    const full = label(title) || command;
    const short = label(shortTitle) || full;
    viewActions.set(command, { title: typeof short === 'string' ? short : command, name: typeof full === 'string' ? full : command, category: label(category), icon });
    return { id: command, title: [label(category), full].filter(Boolean).join(': ') };
  });
  for (const submenu of many(contributes.submenus)) {
    if (submenu?.label) submenu.label = label(submenu.label);
  }
  for (const theme of many(contributes.themes)) {
    if (theme?.label) theme.label = label(theme.label);
  }
  const events = new Set(manifest.activationEvents);
  if (events.delete('onUri')) events.add('onUri:' + id.toLowerCase());
  for (const command of commands) events.add('onCommand:' + command.id);
  for (const provider of many(contributes.mcpServerDefinitionProviders)) {
    if (typeof provider?.id === 'string') events.add('onMcpCollection:' + provider.id);
  }
  if (many(contributes.speechProviders).length) events.add('onSpeech');
  for (const provider of many(contributes.authentication)) events.add('onAuthenticationRequest:' + provider.id);
  for (const provider of many(contributes.linkPresentationProviders)) {
    if (typeof provider?.id === 'string' && provider.id) events.add('onLinkPresentation:' + provider.id);
  }
  for (const tool of many(contributes.languageModelTools)) {
    if (typeof tool?.name !== 'string' || !tool.name) continue;
    events.add('onLanguageModelTool:' + tool.name);
    for (const field of ['displayName', 'modelDescription', 'userDescription']) {
      if (typeof tool[field] === 'string') tool[field] = label(tool[field]);
    }
  }
  for (const provider of many(contributes.languageModelChatProviders)) {
    if (typeof provider?.vendor === 'string' && provider.vendor) events.add('onLanguageModelChatProvider:' + provider.vendor);
  }
  for (const language of many(contributes.languages)) events.add('onLanguage:' + language.id);
  // The help for people who use a screen reader is a proposed part of the manifest.
  const mayHelp = !!manifest.enabledApiProposals?.includes('contribAccessibilityHelpContent');
  const help = ({ accessibilityHelpContent: text }) => mayHelp && typeof text === 'string' && label(text) || undefined;
  const customEditors = many(contributes.customEditors).filter(editor => editor?.viewType)
    .map(editor => ({ ...editor, displayName: label(editor.displayName) || editor.viewType, help: help(editor) }));
  for (const editor of customEditors) events.add('onCustomEditor:' + editor.viewType);
  for (const notebook of many(contributes.notebooks)) {
    if (notebook.type) events.add('onNotebookSerializer:' + notebook.type);
  }
  for (const renderer of many(contributes.notebookRenderer)) {
    if (renderer?.id) events.add('onRenderer:' + renderer.id);
  }
  for (const profile of many(contributes.terminal?.profiles)) {
    if (typeof profile?.id !== 'string' || !profile.id) continue;
    profile.title = label(profile.title) || profile.id;
    events.add('onTerminalProfile:' + profile.id);
  }
  for (const fix of many(contributes.terminalQuickFixes)) {
    if (typeof fix?.id === 'string' && fix.id) events.add('onTerminalQuickFixRequest:' + fix.id);
  }
  for (const task of many(contributes.taskDefinitions)) events.add('onTaskType:' + task.type);
  for (const debuggerType of many(contributes.debuggers)) {
    if (debuggerType?.type) events.add('onDebugResolve:' + debuggerType.type);
  }
  for (const visualizer of many(contributes.debugVisualizers)) {
    if (visualizer?.id) events.add('onDebugVisualizer:' + visualizer.id);
  }
  const containers = new Map();
  for (const [location, entries] of Object.entries(contributes.viewsContainers ?? {})) {
    for (const entry of many(entries)) {
      if (typeof entry?.id !== 'string' || !entry.id) continue;
      const command = containerPrefix + entry.id;
      const title = label(entry.title) || command;
      containers.set(entry.id, { id: command, location, title, when: entry.when, icon: entry.icon });
      if (!commands.some(entry => entry.id === command)) commands.push({ id: command, title: 'View: Show ' + title });
    }
  }
  const views = new Map();
  for (const [container, entries] of Object.entries(contributes.views ?? {})) {
    if (!mayHaveViews(container, manifest)) continue;
    for (const view of many(entries)) {
      if (!view?.id) continue;
      const command = view.id + '.focus';
      const title = label(view.name) || view.id;
      events.add('onView:' + view.id);
      views.set(command, { viewId: view.id, title, tree: view.type !== 'webview', extensionId: id, container, when: view.when,
        context: label(view.contextualTitle) || undefined, icon: view.icon,
        collapsed: view.visibility === 'collapsed' || undefined,
        hidden: view.visibility === 'hidden' || undefined,
        // Only the owner of a container shares out its room.
        size: containers.has(container) && view.initialSize > 0 ? Number(view.initialSize) : undefined,
        help: help(view),
        ...remoteView(container, view) });
      if (!commands.some(entry => entry.id === command)) commands.push({ id: command, title: say`Show ${title}` });
    }
  }
  const description = {
    ...manifest,
    displayName: label(manifest.displayName), description: label(manifest.description),
    l10n: bundleDirectory(manifest.l10n),
    identifier: new ExtensionIdentifier(id),
    extensionLocation: URI.file(root),
    isBuiltin: false, isUserBuiltin: false, isUnderDevelopment: isDeveloped(root), targetPlatform: 'undefined',
  };
  const welcome = welcomeContents(many(contributes.viewsWelcome), label, manifest.enabledApiProposals);
  const guides = walkthroughs(contributes.walkthroughs, { id, root, icon: manifest.icon, source: label(manifest.displayName) || name, label });
  for (const guide of guides) events.add('onWalkthrough:' + guide.id.slice(id.length + 1));
  return { description, label, views, containers, welcome, guides, viewActions, customEditors, events: [...events],
    info: { id, name: label(manifest.displayName) || name, version, description: label(manifest.description) || '',
      categories: texts(manifest.categories), commands,
      dependencies: texts(manifest.extensionDependencies), pack: texts(manifest.extensionPack),
      // Where people report problems, or else where the code is.
      links: [manifest.bugs, manifest.repository].map(link => link?.url ?? link).filter(link => typeof link === 'string'),
      contributes: [...Object.keys(contributes).filter(key => contributes[key] && contributes[key].length !== 0),
        // The page of an extension has tables for these too.
        ...['activationEvents', 'enabledApiProposals'].filter(key => manifest[key]?.length)] } };
}

/** The extensions that build-extensions.mjs made: all of them for `*`, or those with these names. */
function bundledExtensions(names) {
  const dir = resolve(import.meta.dirname, 'extensions');
  if (!names || !existsSync(dir)) return [];
  const wanted = names.split(',');
  return readdirSync(dir).filter(name => names === '*' || wanted.includes(name)).map(name => join(dir, name));
}

/** The picture of a container or a view: a codicon or a file of the extension. */
function artwork(value, root) {
  const file = typeof value === 'string' && value.length <= 512 && /\.(svg|png)$/i.test(value);
  return codicon(value) ?? (file && root >= 0 ? { root, path: value } : undefined);
}

// The levels that logs start with. The app writes this file, and `--log` counts more.
export function logLevels(dataDir, asked = process.env.CODE_GPUI_LOG_LEVELS) {
  let saved;
  try { saved = read(join(dataDir, 'log-levels.json')); } catch { /* All logs have the usual level. */ }
  const now = asked ? JSON.parse(asked) : {};
  const number = name => ['off', 'trace', 'debug', 'info', 'warning', 'error'].indexOf(name);
  const base = number(now.default ?? saved?.default);
  const own = Object.entries({ ...saved?.extensions, ...now.extensions }).map(([id, name]) => [id, number(name)]);
  return { base: base < 0 ? 3 : base, extensions: own.filter(([, level]) => level >= 0) };
}

export async function setup(workspace, roots, report, mode) {
  const appLanguage = hostLanguage();
  let nextRoot = roots.length;
  const builtins = [];
  if (process.env.CODE_GPUI_BUILTIN_TYPESCRIPT === '1') builtins.push(resolve(import.meta.dirname, 'typescript'));
  if (process.env.CODE_GPUI_BUILTIN_JSON === '1') builtins.push(resolve(import.meta.dirname, '../builtin/json'));
  if (process.env.CODE_GPUI_BUILTIN_CSS === '1') builtins.push(resolve(import.meta.dirname, '../builtin/css'));
  if (process.env.CODE_GPUI_BUILTIN_HTML === '1') builtins.push(resolve(import.meta.dirname, '../builtin/html'));
  if (process.env.CODE_GPUI_BUILTIN_MARKDOWN === '1') builtins.push(resolve(import.meta.dirname, 'markdown'));
  if (process.env.CODE_GPUI_BUILTIN_EMMET === '1') builtins.push(resolve(import.meta.dirname, 'emmet'));
  if (process.env.CODE_GPUI_BUILTIN_NOTEBOOKS === '1') {
    builtins.push(...['ipynb', 'notebook-renderers'].map(name => resolve(import.meta.dirname, 'notebooks', name)));
  }
  builtins.push(...bundledExtensions(process.env.CODE_GPUI_BUILTIN_EXTENSIONS));
  let disabled = JSON.parse(process.env.CODE_GPUI_DISABLED_EXTENSIONS ?? '[]');
  const packs = await packedMessages(roots, appLanguage, disabled);
  roots = [...builtins, ...roots];
  const candidates = [], both = [];
  const activationEvents = Object.create(null);
  for (const [index, root] of roots.entries()) {
    try {
      const item = await loadExtension(root, appLanguage, packs);
      item.rootIndex = index - builtins.length;
      item.description.isBuiltin = index < builtins.length;
      const key = item.info.id.toLowerCase();
      item.far = mode.far?.extensions[item.rootIndex - mode.far.first];
      if (item.far) {
        both.push(item);
        continue;
      }
      const other = candidates.findIndex(({ info }) => info.id.toLowerCase() === key);
      if (other >= 0) {
        // The one that somebody works on counts, wherever another copy comes from.
        if (candidates[other].description.isUnderDevelopment) continue;
        if (!item.description.isUnderDevelopment) throw new Error('Duplicate extension ' + key);
        candidates.splice(other, 1);
      }
      activationEvents[key] = item.events;
      candidates.push(item);
    } catch (error) {
      report(error);
    }
  }
  // Whoever works on an extension wants to see it.
  disabled = disabled.filter(id => !candidates.some(({ info, description }) => description.isUnderDevelopment && info.id.toLowerCase() === id));
  const chosen = mode.remote === undefined ? undefined : choose([...candidates, ...both], { ...mode, authority: mode.remote, trusted: mode.granted, added: runsGit(mode) ? [GIT] : [] });
  if (chosen) {
    candidates.splice(0, candidates.length, ...[...chosen.values()].map(({ item }) => item).sort((a, b) => a.rootIndex - b.rootIndex));
    for (const item of candidates) activationEvents[item.info.id.toLowerCase()] = item.events;
  }
  // Resolve disabled dependency chains before building any registry. In
  // particular, merely omitting activation events still allows activation
  // through vscode.extensions.getExtension(id).activate() or a dependency.
  delete process.env.CODE_GPUI_DISABLED_EXTENSIONS;
  const useless = uselessDebuggers(Object.keys(activationEvents).filter(id => !disabled.includes(id)));
  for (const id of useless) delete activationEvents[id];
  candidates.splice(0, candidates.length, ...candidates.filter(item => !useless.includes(item.info.id)));
  // Code OSS's Git bridge only looks up vscode.git. Never shadow a supplied
  // extension (including disabled copies) with our own API.
  if (process.env.CODE_GPUI_BUILTIN_GIT === '1' && !chosen && !activationEvents['vscode.git'] && !disabled.includes('vscode.git')) {
    const local = await loadExtension(resolve(import.meta.dirname, 'git'), appLanguage, packs);
    local.description.isBuiltin = true;
    local.rootIndex = -1;
    activationEvents['vscode.git'] = local.events;
    candidates.push(local);
  }
  function findBlocked(disabled, candidates) {
    const blocked = new Map(disabled.map(id => [id, id]));
    const dependents = new Map();
    for (const item of candidates) {
      if (item.description.isBuiltin) continue;
      for (const dependency of many(item.description.extensionDependencies)) {
        if (typeof dependency !== 'string') continue;
        const key = dependency.toLowerCase();
        if (!dependents.has(key)) dependents.set(key, []);
        dependents.get(key).push(item.info.id.toLowerCase());
      }
    }
    // Map iteration visits new entries as they are appended, including
    // transitive dependents. A cycle visits each extension at most once.
    for (const [id, reason] of blocked) {
      for (const next of dependents.get(id) ?? []) {
        if (!blocked.has(next)) blocked.set(next, reason);
      }
    }
    return blocked;
  }
  let blocked = findBlocked(disabled, candidates);
  const kept = chosen ? new Map([...chosen].flatMap(([id, { item: _, ...limits }]) => Object.keys(limits).length ? [[id, limits]] : [])) : restrict(candidates, mode);
  const inactive = [];
  const extensions = [];
  const off = [];
  let activeRoot = 0;
  for (const item of candidates) {
    const id = item.info.id.toLowerCase();
    const limits = item.info.restricted = kept.get(id);
    if (item.far) item.info.far = { builtin: item.far.builtin };
    if (item.description.isBuiltin) {
      // The list of built-in extensions keeps the ones that are turned off.
      if (disabled.includes(id) || limits?.off) {
        delete activationEvents[id];
        off.push(item);
        continue;
      }
    } else {
      // Report the original launch slot for staged VSIX validation. Native
      // icon lookups instead index only the compacted list of active roots.
      item.info.root = item.rootIndex;
      if (blocked.has(id) || limits?.off) {
        delete activationEvents[id];
        inactive.push({ ...item.info, commands: [], blockedBy: blocked.get(id) });
        continue;
      }
      item.rootIndex = activeRoot++;
    }
    extensions.push(item);
  }
  const viewActions = new Map();
  function nameActions() {
    const icons = collectIcons(extensions);
    for (const entry of extensions) {
      for (const [id, { icon, ...names }] of entry.viewActions) viewActions.set(id, { ...names, ...codicon(icon) });
    }
    return icons;
  }
  const icons = nameActions();
  const defaults = Object.create(null);
  defaults['workbench.productIconTheme'] = 'Default';
  defaults['workbench.iconTheme'] = 'vs-seti';
  defaults['workbench.editor.centeredLayoutAutoResize'] = true;
  defaults['workbench.editor.centeredLayoutFixedWidth'] = false;
  defaults['workbench.editor.closeEmptyGroups'] = true;
  defaults['workbench.editor.focusRecentEditorAfterClose'] = true;
  defaults['workbench.editor.openSideBySideDirection'] = 'right';
  defaults['workbench.editor.useModal'] = 'some';
  defaults['workbench.editor.splitInGroupLayout'] = 'horizontal';
  defaults['workbench.editor.hiddenEditorTypes'] = [];
  const tabs = {
    'enablePreviewFromCodeNavigation': false, 'revealIfOpen': false, 'closeOnFileDelete': false,
    'showTabs': 'multiple', 'editorActionsLocation': 'default', 'tabSizing': 'fit', 'tabSizingFixedMinWidth': 50,
    'tabSizingFixedMaxWidth': 160, 'pinnedTabSizing': 'normal', 'pinnedTabsOnSeparateRow': false,
    'preventPinnedEditorClose': 'keyboardAndMouse', 'wrapTabs': false, 'newTabButton': false, 'scrollToSwitchTabs': false,
    ...process.platform === 'darwin' && { 'swipeToNavigate': false },
    'highlightModifiedTabs': false, 'labelFormat': 'default', 'untitled.labelFormat': 'content',
    'customLabels.enabled': true, 'showIcons': true, 'showTabIndex': false, 'tabActionLocation': 'right',
    'tabActionCloseVisibility': true, 'tabActionUnpinVisibility': true,
    'doubleClickTabToToggleEditorGroupSizes': 'expand', 'splitOnDragAndDrop': true, 'limit.enabled': false,
    'limit.value': 10, 'limit.excludeDirty': false, 'limit.perEditorGroup': false,
    'navigationScope': 'default', 'mouseBackForwardToNavigate': true,
    'restoreViewState': true, 'sharedViewState': false, 'restoreEditors': true, 'splitSizing': 'auto',
    'dragToOpenWindow': true, 'tabActionReserveSpace': true, 'alwaysShowEditorActions': false,
    'titleScrollbarSizing': 'default', 'titleScrollbarVisibility': 'auto',
    'decorations.badges': true, 'decorations.colors': true,
    'languageDetection': true, 'historyBasedLanguageDetection': true, 'preferHistoryBasedLanguageDetection': false,
    'languageDetectionHints': { untitledEditors: true, notebookEditors: true },
  };
  for (const [key, value] of Object.entries(tabs)) defaults['workbench.editor.' + key] = value;
  const explorer = {
    'autoReveal': true, 'autoRevealExclude': { '**/node_modules': true, '**/bower_components': true },
    'compactFolders': true, 'sortOrder': 'default', 'sortOrderLexicographicOptions': 'default',
    'decorations.colors': true, 'decorations.badges': true,
    'sortOrderReverse': false, 'expandSingleFolderWorkspaces': true, 'enableDragAndDrop': true,
    'confirmDragAndDrop': true, 'confirmDelete': true, 'confirmPasteNative': true,
    'openEditors.visible': 9, 'openEditors.minVisible': 0, 'openEditors.sortOrder': 'editorOrder',
    'incrementalNaming': 'simple', 'autoOpenDroppedFile': true, 'copyPathSeparator': 'auto',
    'copyRelativePathSeparator': 'auto', 'fileNesting.enabled': false, 'fileNesting.expand': true,
    'fileNesting.patterns': {
      '*.ts': '${capture}.js', '*.js': '${capture}.js.map, ${capture}.min.js, ${capture}.d.ts',
      '*.jsx': '${capture}.js', '*.tsx': '${capture}.ts', 'tsconfig.json': 'tsconfig.*.json',
      'package.json': 'package-lock.json, yarn.lock, pnpm-lock.yaml, bun.lockb, bun.lock',
    },
  };
  for (const [key, value] of Object.entries(explorer)) defaults['explorer.' + key] = value;
  const outline = {
    'outline.icons': true, 'outline.collapseItems': 'alwaysExpand', 'outline.problems.enabled': true,
    'outline.problems.colors': true, 'outline.problems.badges': true,
    ...Object.fromEntries([
      'Files', 'Modules', 'Namespaces', 'Packages', 'Classes', 'Methods', 'Properties', 'Fields',
      'Constructors', 'Enums', 'Interfaces', 'Functions', 'Variables', 'Constants', 'Strings', 'Numbers',
      'Booleans', 'Arrays', 'Objects', 'Keys', 'Null', 'EnumMembers', 'Structs', 'Events', 'Operators',
      'TypeParameters',
    ].map(kind => ['outline.show' + kind, true])),
  };
  Object.assign(defaults, outline, {
    'problems.visibility': true, 'problems.defaultViewMode': 'tree', 'problems.autoReveal': true,
    'problems.decorations.enabled': true, 'problems.sortOrder': 'severity', 'problems.showCurrentInStatus': false,
  });
  defaults['output.smartScroll.enabled'] = true;
  // Breadcrumbs know the same kinds of symbols.
  for (const key of Object.keys(outline)) {
    if (key.startsWith('outline.show')) defaults[key.replace('outline', 'breadcrumbs')] = true;
  }
  Object.assign(defaults, {
    'breadcrumbs.enabled': true, 'breadcrumbs.filePath': 'on', 'breadcrumbs.symbolPath': 'on',
    'breadcrumbs.symbolSortOrder': 'position', 'breadcrumbs.icons': true, 'breadcrumbs.symbolPathSeparator': '.',
    'breadcrumbs.showInUntitledFiles': false, 'breadcrumbs.showEditorType': true,
  });
  defaults['files.enableTrash'] = true;
  defaults['terminal.explorerKind'] = 'integrated';
  // The app chooses on Linux what is there, and Debian has this name for it.
  Object.assign(defaults, {
    'terminal.external.windowsExec': (process.env.windir ?? 'C:\\Windows') + '\\System32\\cmd.exe',
    'terminal.external.osxExec': 'Terminal.app', 'terminal.external.linuxExec': 'x-terminal-emulator',
  });
  defaults['terminal.sourceControlRepositoriesKind'] = 'integrated';
  defaults['workbench.editor.customLabels.patterns'] = {};
  defaults['workbench.editor.autoLockGroups'] = {
    terminalEditor: true, 'mainThreadWebview-simpleBrowser.view': true, 'mainThreadWebview-browserPreview': true,
  };
  defaults['window.density.editorTabHeight'] = 'default';
  // VS Code has cards by default. Here somebody turns them on.
  defaults['workbench.experimental.modernUI'] = false;
  defaults['workbench.experimental.modernUIUppercaseViewHeaders'] = false;
  defaults['workbench.experimental.modernUIEditorTabStyle'] = 'connected';
  defaults['window.density.layout'] = 'default';
  defaults['workbench.sizeCustomizations'] = {};
  const mac = process.platform === 'darwin';
  const frame = {
    'title': (mac ? '' : '${dirty}') + '${activeEditorShort}${separator}${rootName}${separator}${folderLocation}${separator}${profileName}' + (mac ? '' : '${separator}${appName}'),
    'titleSeparator': mac ? ' \u2014 ' : ' - ', 'menuBarVisibility': 'classic',
    'enableMenuBarMnemonics': true, 'customMenuBarAltFocus': true, 'commandCenter': true,
    'customTitleBarVisibility': 'auto', 'zoomLevel': 0, 'zoomPerWindow': true,
    'restoreWindows': 'all', 'restoreFullscreen': false, 'newWindowDimensions': 'default',
    'openFilesInNewWindow': 'off', 'openFoldersInNewWindow': 'default', 'confirmBeforeClose': 'never', 'closeWhenEmpty': false,
    'newWindowProfile': null, 'autoDetectColorScheme': false, 'autoDetectHighContrast': true,
    'confirmSaveUntitledWorkspace': true, 'openWithoutArgumentsInNewWindow': mac ? 'off' : 'on',
    'doubleClickIconToClose': false, 'border': 'default',
    'titleBarStyle': 'custom', 'menuStyle': mac ? 'native' : 'inherit', 'dialogStyle': 'native',
    ...!mac && { 'controlsStyle': 'native' },
    ...(mac ? { 'nativeTabs': false, 'nativeFullScreen': true, 'clickThroughInactive': true } : {}),
  };
  for (const [key, value] of Object.entries(frame)) defaults['window.' + key] = value;
  const themes = {
    'workbench.colorTheme': 'Dark 2026', 'workbench.preferredDarkColorTheme': 'Dark 2026',
    'workbench.preferredLightColorTheme': 'Light 2026',
    'workbench.preferredHighContrastColorTheme': 'Default High Contrast',
    'workbench.preferredHighContrastLightColorTheme': 'Default High Contrast Light',
  };
  Object.assign(defaults, themes);
  defaults['files.hotExit'] = 'onExit';
  defaults['security.workspace.trust.emptyWindow'] = true;
  defaults['security.promptForLocalFileProtocolHandling'] = true;
  defaults['security.promptForRemoteFileProtocolHandling'] = true;
  defaults['security.workspace.trust.banner'] = 'untilDismissed';
  defaults['network.meteredConnection'] = 'auto';
  defaults['security.workspace.trust.startupPrompt'] = 'once';
  defaults['security.workspace.trust.enabled'] = true;
  defaults['security.workspace.trust.untrustedFiles'] = 'prompt';
  if (process.platform === 'win32') {
    defaults['security.restrictUNCAccess'] = true;
    defaults['security.allowedUNCHosts'] = [];
  }
  defaults['workbench.layoutControl.enabled'] = true;
  defaults['workbench.navigationControl.enabled'] = true;
  defaults['workbench.view.alwaysShowHeaderActions'] = false;
  defaults['workbench.view.showQuietly'] = {};
  const search = {
    'mode': 'view', 'searchOnType': true, 'searchOnTypeDebouncePeriod': 300, 'smartCase': false,
    'maxResults': 20000, 'sortOrder': 'default', 'defaultViewMode': 'list', 'collapseResults': 'alwaysExpand',
    'showLineNumbers': false, 'useReplacePreview': true, 'actionsPosition': 'right',
    'decorations.colors': true, 'decorations.badges': true, 'seedWithNearestWord': false, 'seedOnFocus': false,
    'quickOpen.includeHistory': true, 'quickOpen.includeSymbols': false,
    'quickOpen.history.filterSortOrder': 'default', 'quickAccess.preserveInput': false,
    'searchEditor.singleClickBehaviour': 'default', 'searchEditor.doubleClickBehaviour': 'goToLocation', 'searchEditor.focusResultsOnSearch': false,
    'searchEditor.reusePriorSearchConfiguration': false, 'searchEditor.defaultNumberOfContextLines': 1,
    'ripgrep.maxThreads': 0, 'experimental.useIgnoreFilesInFindFiles': false, 'experimental.closedNotebookRichContentResults': false, ...(mac ? { 'globalFindClipboard': false } : {}),
  };
  for (const [key, value] of Object.entries(search)) defaults['search.' + key] = value;
  if (process.platform !== 'win32') defaults['application.shellEnvironmentResolutionTimeout'] = 10;
  defaults['workbench.quickOpen.closeOnFocusLost'] = true;
  defaults['workbench.quickOpen.preserveInput'] = false;
  defaults['workbench.settings.settingsSearchTocBehavior'] = 'filter';
  defaults['workbench.settings.applyToAllProfiles'] = [];
  defaults['workbench.commandPalette.history'] = 50;
  defaults['workbench.commandPalette.preserveInput'] = false;
  defaults['workbench.commandPalette.experimental.suggestCommands'] = false;
  // VS Code checks by default. Here IDs only leave the computer when someone asks for it.
  defaults['extensions.autoCheckUpdates'] = false;
  defaults['extensions.autoUpdate'] = 'off';
  defaults['extensions.autoUpdateDelay'] = 12;
  defaults['extensions.confirmedUriHandlerExtensionIds'] = [];
  defaults['extensions.closeExtensionDetailsOnViewChange'] = false;
  defaults['extensions.allowOpenInModalEditor'] = false;
  defaults['extensions.ignoreRecommendations'] = false;
  defaults['extensions.supportNodeGlobalNavigator'] = false;
  defaults['extensions.webWorker'] = 'auto';
  defaults['extensions.experimental.affinity'] = {};
  defaults['extensions.supportVirtualWorkspaces'] = {};
  defaults['extensions.supportUntrustedWorkspaces'] = {};
  defaults['remote.extensionKind'] = { 'pub.name': ['ui'] };
  defaults['extensions.allowed'] = '*';
  defaults['extensions.verifySignature'] = true;
  defaults['extensions.requestTimeout'] = 60000;
  defaults['extensions.autoRestart'] = false;
  defaults['extensions.experimental.issueQuickAccess'] = true;
  defaults['extensions.experimental.deferredStartupFinishedActivation'] = false;
  defaults['extensions.showRecommendationsOnlyOnDemand'] = false;
  defaults['workbench.list.defaultFindMode'] = 'highlight';
  defaults['workbench.list.defaultFindMatchType'] = 'fuzzy';
  defaults['workbench.list.typeNavigationMode'] = 'automatic';
  defaults['workbench.list.openMode'] = 'singleClick';
  defaults['workbench.list.multiSelectModifier'] = 'ctrlCmd';
  defaults['workbench.tree.expandMode'] = 'singleClick';
  defaults['workbench.tree.indent'] = 8;
  defaults['workbench.tree.renderIndentGuides'] = 'onHover';
  defaults['workbench.tree.enableStickyScroll'] = true;
  defaults['workbench.tree.stickyScrollMaxItemCount'] = 7;
  defaults['workbench.list.horizontalScrolling'] = false;
  defaults['workbench.list.scrollByPage'] = false;
  defaults['terminal.integrated.allowMnemonics'] = false;
  defaults['workbench.panel.defaultLocation'] = 'bottom';
  defaults['workbench.sideBar.location'] = 'left';
  defaults['workbench.statusBar.visible'] = true;
  defaults['workbench.activityBar.location'] = 'default';
  defaults['workbench.activityBar.compact'] = false;
  defaults['workbench.activityBar.autoHide'] = false;
  defaults['workbench.activityBar.iconClickBehavior'] = 'toggle';
  defaults['workbench.layoutControl.type'] = 'both';
  defaults['workbench.panel.opensMaximized'] = 'preserve';
  defaults['workbench.panel.showLabels'] = true;
  defaults['workbench.secondarySideBar.showLabels'] = true;
  defaults['workbench.namedLayouts.enabled'] = false;
  defaults['workbench.secondarySideBar.defaultVisibility'] = 'visibleInWorkspace';
  defaults['workbench.secondarySideBar.forceMaximized'] = false;
  defaults['workbench.sash.size'] = 4;
  defaults['workbench.sash.hoverDelay'] = 300;
  defaults['workbench.sash.autoHideGrippers'] = true;
  defaults['workbench.sash.autoHideGrippersDelay'] = 2000;
  defaults['workbench.fontAliasing'] = 'default';
  defaults['window.systemColorTheme'] = 'default';
  defaults['workbench.hover.delay'] = mac ? 1500 : 500;
  defaults['workbench.externalBrowser'] = '';
  // VS Code looks for updates by itself. This app asks nobody until somebody tells it to.
  defaults['issueReporter.additionalRepositories'] = [];
  defaults['issueReporter.wizard.layout'] = 'detailed';
  defaults['issueReporter.wizard.openLocation'] = 'window';
  defaults['issueReporter.wizard.fullWorkspaceScan'] = true;
  defaults['update.mode'] = 'manual';
  defaults['update.enableWindowsBackgroundUpdates'] = true;
  defaults['update.titleBar'] = true;
  defaults['update.showReleaseNotes'] = true;
  defaults['update.showPostInstallInfo'] = false;
  defaults['update.showOutdatedBuildReminder'] = true;
  defaults['workbench.notifications.position'] = 'bottom-right';
  defaults['workbench.notifications.showInTitleBar'] = true;
  defaults['workbench.startupEditor'] = 'welcomePage';
  defaults['workbench.tips.enabled'] = true;
  defaults['workbench.welcomePage.walkthroughs.openOnInstall'] = true;
  defaults['workbench.browser.openLocalhostLinks'] = false;
  defaults['workbench.browser.showInTitleBar'] = 'whenOpen';
  defaults['workbench.browser.searchEngine'] = 'bing';
  defaults['workbench.browser.maxHistoryEntries'] = 200;
  defaults['workbench.browser.newTabPlacement'] = 'activeGroup';
  defaults['workbench.browser.pageZoom'] = 'Match Window';
  defaults['workbench.browser.dataStorage'] = 'default';
  defaults['workbench.browser.userAgent'] = '';
  defaults['workbench.browser.autoReloadOnFileChange'] = true;
  defaults['workbench.externalUriOpeners'] = {};
  defaults['workbench.trustedDomains.promptInTrustedWorkspace'] = false;
  defaults['workbench.reduceMotion'] = 'auto';
  defaults['workbench.editor.openPositioning'] = 'right';
  Object.assign(defaults, {
    'screencastMode.verticalOffset': 20, 'screencastMode.fontSize': 56, 'screencastMode.keyboardOverlayTimeout': 800,
    'screencastMode.keyboardOptions': { showKeys: true, showKeybindings: true, showCommands: true,
      showCommandGroups: false, showSingleEditorCursorMoves: true },
    'screencastMode.mouseIndicatorColor': '#FF0000', 'screencastMode.mouseIndicatorSize': 20,
  });
  defaults['zenMode.fullScreen'] = true;
  defaults['zenMode.centerLayout'] = true;
  defaults['zenMode.showTabs'] = 'multiple';
  defaults['zenMode.hideStatusBar'] = true;
  defaults['zenMode.hideActivityBar'] = true;
  defaults['zenMode.hideLineNumbers'] = true;
  defaults['zenMode.restore'] = true;
  defaults['zenMode.silentNotifications'] = true;
  Object.assign(defaults, {
    'editor.folding': true, 'editor.foldingStrategy': 'auto', 'editor.foldingMaximumRegions': 5000,
    'editor.indentSize': 'tabSize', 'editor.semanticHighlighting.enabled': 'configuredByTheme',
    'files.associations': {}, 'files.defaultLanguage': '', 'files.autoGuessEncoding': false,
    'files.candidateGuessEncodings': [], 'http.proxyAuthorization': null, 'http.proxyKerberosServicePrincipal': '',
    'notebook.showCellStatusBar': 'visible', 'search.followSymlinks': true,
    'remote.autoForwardPorts': true, 'remote.autoForwardPortsFallback': 20, 'remote.autoForwardPortsSource': 'process', 'remote.forwardOnOpen': true,
    'remote.localPortHost': 'localhost', 'remote.restoreForwardedPorts': true, 'remote.defaultExtensionsIfInstalledLocally': [],
    'terminal.integrated.drawBoldTextInBrightColors': true,
  });
  defaults['editor.comments.insertSpace'] = true;
  if (process.platform === 'win32') defaults['keyboard.mapAltGrToCtrlAlt'] = false;
  defaults['editor.comments.ignoreEmptyLines'] = true;
  defaults['editor.detectIndentation'] = true;
  const typing = { autoIndent: 'full', autoClosingBrackets: 'languageDefined', autoClosingQuotes: 'languageDefined',
    autoClosingComments: 'languageDefined', autoClosingOvertype: 'auto', autoClosingDelete: 'auto', autoSurround: 'languageDefined',
    useTabStops: true, stickyTabStops: false, tabFocusMode: false, trimAutoWhitespace: true, trimWhitespaceOnDelete: false,
    linkedEditing: false, renameOnType: false };
  const cursor = { cursorStyle: 'line', cursorWidth: 0, cursorBlinking: 'blink', overtypeCursorStyle: 'block', overtypeOnPaste: true };
  for (const [key, value] of Object.entries({ ...typing, ...cursor })) defaults['editor.' + key] = value;
  defaults['editor.fontSize'] = 13;
  const fonts = {
    fontFamily: { darwin: "Menlo, Monaco, 'Courier New', monospace", win32: "Consolas, 'Courier New', monospace" }[process.platform]
      ?? "'Droid Sans Mono', monospace",
    fontWeight: 'normal', fontLigatures: false, fontVariations: false, mouseWheelZoom: false,
    codeLensFontFamily: '', codeLensFontSize: 0,
  };
  for (const [key, value] of Object.entries(fonts)) defaults['editor.' + key] = value;
  const scrolling = {
    scrollBeyondLastLine: true, smoothScrolling: false, inertialScroll: false, scrollPredominantAxis: true,
    mouseWheelScrollSensitivity: 1, fastScrollSensitivity: 5,
    cursorSurroundingLines: 0, cursorSurroundingLinesStyle: 'default', 'padding.top': 0, 'padding.bottom': 0,
    'scrollbar.vertical': 'auto', 'scrollbar.horizontal': 'auto',
    'scrollbar.verticalScrollbarSize': 14, 'scrollbar.horizontalScrollbarSize': 12,
    'scrollbar.scrollByPage': false, 'scrollbar.ignoreHorizontalScrollbarInContentHeight': false,
    overviewRulerBorder: true, hideCursorInOverviewRuler: false,
  };
  const lines = {
    renderLineHighlight: 'line', renderLineHighlightOnlyWhenFocus: false, lineNumbersMinChars: 5,
    renderFinalNewline: process.platform === 'linux' ? 'dimmed' : 'on', glyphMargin: true,
    showFoldingControls: 'mouseover', foldingHighlight: true, foldingImportsByDefault: false,
    unfoldOnClickAfterEndOfLine: false, cursorHeight: 0, cursorSmoothCaretAnimation: 'off',
    renderValidationDecorations: 'editable', showUnused: true, showDeprecated: true,
  };
  const selecting = {
    multiCursorModifier: 'alt', multiCursorLimit: 10000, columnSelection: false, dragAndDrop: true,
    mouseMiddleClickAction: 'default', scrollOnMiddleClick: false, doubleClickSelectsBlock: true, roundedSelection: true,
    selectionHighlight: true, selectionHighlightMaxLength: 200, selectionHighlightMultiline: false,
    selectedTextMatchMode: 'findOptions', 'smartSelect.selectLeadingAndTrailingWhitespace': true, 'smartSelect.selectSubwords': true,
  };
  const finding = {
    'find.seedSearchStringFromSelection': 'always', 'find.findOnType': true, 'find.cursorMoveOnType': true,
    'find.autoFindInSelection': 'never', 'find.loop': true, 'find.closeOnResult': false, 'find.addExtraSpaceOnTop': true,
    'find.globalFindClipboard': false, 'find.history': 'workspace', 'find.replaceHistory': 'workspace',
  };
  const copying = {
    emptySelectionClipboard: true, copyWithSyntaxHighlighting: true, selectionClipboard: true, multiCursorPaste: 'spread', autoIndentOnPaste: false, autoIndentOnPasteWithinString: true,
    formatOnPaste: false,
  };
  const going = {
    'gotoLocation.multiple': null, 'gotoLocation.multipleDefinitions': 'peek', 'gotoLocation.multipleTypeDefinitions': 'peek',
    'gotoLocation.multipleDeclarations': 'peek', 'gotoLocation.multipleImplementations': 'peek', 'gotoLocation.multipleReferences': 'peek',
    'gotoLocation.alternativeDefinitionCommand': 'editor.action.goToReferences',
    'gotoLocation.alternativeTypeDefinitionCommand': 'editor.action.goToReferences',
    'gotoLocation.alternativeDeclarationCommand': 'editor.action.goToReferences',
    'gotoLocation.alternativeImplementationCommand': '', 'gotoLocation.alternativeReferenceCommand': '',
    definitionLinkOpensInPeek: false, stablePeek: false, peekWidgetDefaultFocus: 'tree',
  };
  const letters = {
    renderControlCharacters: true, unusualLineTerminators: 'prompt', maxTokenizationLineLength: 20000, largeFileOptimizations: true,
    wordWrap: 'off', wordWrapColumn: 80, wordSegmenterLocales: [], wordWrapIndicator: false, wrappingIndent: 'same',
    'unicodeHighlight.nonBasicASCII': 'inUntrustedWorkspace', 'unicodeHighlight.invisibleCharacters': true,
    'unicodeHighlight.ambiguousCharacters': true, 'unicodeHighlight.includeComments': 'inUntrustedWorkspace',
    'unicodeHighlight.includeStrings': true, 'unicodeHighlight.allowedCharacters': {},
    'unicodeHighlight.allowedLocales': { _os: true, _vscode: true },
  };
  const comparing = {
    renderSideBySide: true, renderSideBySideInlineBreakpoint: 900, useInlineViewWhenSpaceIsLimited: true,
    ignoreTrimWhitespace: true, 'hideUnchangedRegions.enabled': false, 'hideUnchangedRegions.contextLineCount': 3,
    'hideUnchangedRegions.minimumLineCount': 3, 'hideUnchangedRegions.revealLineCount': 20, wordWrap: 'inherit',
    renderIndicators: true, renderMarginRevertIcon: true, renderGutterMenu: true, hideOriginalLineNumbers: null,
    diffAlgorithm: 'advanced', maxComputationTime: 5000, maxFileSize: 50,
    'experimental.showMoves': false, 'experimental.showEmptyDecorations': true,
    'experimental.useTrueInlineView': false, codeLens: false,
  };
  for (const [key, value] of Object.entries(comparing)) defaults['diffEditor.' + key] = value;
  Object.assign(defaults, { 'multiDiffEditor.experimental.variant': 'cards', 'multiDiffEditor.syncSplitView': true });
  Object.assign(defaults, { 'mergeEditor.diffAlgorithm': 'advanced', 'mergeEditor.showDeletionMarkers': true });
  const versions = { enabled: true, maxFileSize: 256, maxFileEntries: 50, exclude: {}, mergeWindow: 10 };
  for (const [key, value] of Object.entries(versions)) defaults['workbench.localHistory.' + key] = value;
  for (const [key, value] of Object.entries({ ...scrolling, ...lines, ...selecting, ...finding, ...copying, ...letters, ...going })) defaults['editor.' + key] = value;
  for (const group of ['workbench.list.', 'terminal.integrated.']) {
    Object.assign(defaults, {
      [group + 'mouseWheelScrollSensitivity']: 1, [group + 'fastScrollSensitivity']: 5, [group + 'smoothScrolling']: false,
    });
  }
  Object.assign(defaults, {
    'terminal.integrated.fontFamily': '', 'terminal.integrated.fontSize': 13, 'terminal.integrated.lineHeight': process.platform === 'linux' ? 1.1 : 1,
    'terminal.integrated.fontWeight': 'normal', 'terminal.integrated.fontWeightBold': 'bold',
    'terminal.integrated.fontLigatures.enabled': false, 'terminal.integrated.fontLigatures.featureSettings': '"calt" on',
    'terminal.integrated.mouseWheelZoom': false,
    'terminal.integrated.letterSpacing': 0, 'terminal.integrated.minimumContrastRatio': 4.5,
    'terminal.integrated.cursorStyle': 'block', 'terminal.integrated.cursorStyleInactive': 'outline',
    'terminal.integrated.cursorWidth': 1, 'terminal.integrated.cursorBlinking': false,
    'terminal.integrated.scrollback': 1000, 'terminal.integrated.enableVisualBell': false, 'terminal.integrated.bellDuration': 1000,
    'terminal.integrated.enableBell': false, 'terminal.integrated.enableNotifications': true, 'terminal.integrated.showLinkHover': true,
    'terminal.integrated.inheritEnv': true,
    'terminal.integrated.shellIntegration.timeout': -1, 'terminal.integrated.shellIntegration.environmentReporting': false,
    'terminal.integrated.shellIntegration.history': 100,
    'terminal.integrated.tabs.enableAnimation': true,
    'terminal.integrated.cwd': '', 'terminal.integrated.splitCwd': 'inherited', 'terminal.integrated.defaultLocation': 'view',
    'terminal.integrated.confirmOnKill': 'editor', 'terminal.integrated.confirmOnExit': 'never',
    'terminal.integrated.ignoreProcessNames': ['starship', 'oh-my-posh', 'bash', 'zsh'],
    'terminal.integrated.showExitAlert': true, 'terminal.integrated.hideOnStartup': 'never', 'terminal.integrated.hideOnLastClosed': true,
    'terminal.integrated.tabs.enabled': true, 'terminal.integrated.tabs.hideCondition': 'singleTerminal',
    'terminal.integrated.tabs.showActiveTerminal': 'singleTerminalOrNarrow', 'terminal.integrated.tabs.showActions': 'singleTerminalOrNarrow',
    'terminal.integrated.tabs.location': 'right', 'terminal.integrated.tabs.focusMode': 'doubleClick',
    'terminal.integrated.tabs.separator': ' - ', 'terminal.integrated.tabs.title': '${process}',
    'terminal.integrated.tabs.description': '${task}${separator}${local}${separator}${host}${separator}${cwdFolder}',
    'terminal.integrated.tabs.defaultIcon': 'terminal', 'terminal.integrated.tabs.defaultColor': null,
    'terminal.integrated.copyOnSelection': false,
    'terminal.integrated.rightClickBehavior': { darwin: 'selectWord', win32: 'copyPaste' }[process.platform] ?? 'default',
    'terminal.integrated.middleClickBehavior': 'default', 'terminal.integrated.altClickMovesCursor': true,
    'terminal.integrated.wordSeparators': ' ()[]{}\',"`─‘’“”|', 'terminal.integrated.enableMultiLinePasteWarning': 'auto',
    'terminal.integrated.ignoreBracketedPasteMode': false, 'terminal.integrated.commandsToSkipShell': [],
    'terminal.integrated.sendKeybindingsToShell': false, 'terminal.integrated.allowChords': true,
    'terminal.integrated.macOptionIsMeta': false, 'terminal.integrated.macOptionClickForcesSelection': false,
    'terminal.integrated.shellIntegration.enabled': true,
    'terminal.integrated.stickyScroll.enabled': true, 'terminal.integrated.stickyScroll.maxLineCount': 5,
    'terminal.integrated.stickyScroll.ignoredCommands': ['clear', 'cls', 'clear-host', 'agent', 'agy', 'copilot', 'claude', 'codex', 'gemini'],
    'terminal.integrated.shellIntegration.decorationsEnabled': 'both', 'terminal.integrated.shellIntegration.showCommandGuide': true,
    'terminal.integrated.shellIntegration.quickFixEnabled': true, 'terminal.integrated.resizeDimensionsOverlay.enabled': true,
    'terminal.integrated.focusAfterRun': 'none', 'terminal.integrated.tabStopWidth': 8,
    'terminal.integrated.customGlyphs': true, 'terminal.integrated.rescaleOverlappingGlyphs': true,
    'terminal.integrated.enableImages': false, 'terminal.integrated.enableKittyKeyboardProtocol': true,
    'terminal.integrated.enableWin32InputMode': false,
    'terminal.integrated.localEchoEnabled': 'off', 'terminal.integrated.localEchoLatencyThreshold': 30,
    'terminal.integrated.localEchoStyle': 'dim', 'terminal.integrated.localEchoExcludePrograms': ['vim', 'vi', 'nano', 'tmux'],
    'terminal.integrated.enableFileLinks': 'on',
    'terminal.integrated.enablePersistentSessions': true, 'terminal.integrated.persistentSessionReviveProcess': 'onExit',
    'terminal.integrated.persistentSessionScrollback': 100,
    'terminal.integrated.environmentChangesRelaunch': true, 'terminal.integrated.autoReplies': {},
    'terminal.integrated.detectLocale': 'auto', 'terminal.integrated.useWslProfiles': true,
    'terminal.integrated.allowInUntrustedWorkspace': false, [automation]: null,
    'terminal.integrated.allowedLinkSchemes': ['file', 'http', 'https', 'mailto', 'vscode', 'vscode-insiders'],
    'terminal.integrated.suggest.enabled': true, 'terminal.integrated.suggest.providers': {},
    'terminal.integrated.suggest.quickSuggestions': { commands: 'off', arguments: 'off', unknown: 'off' },
    'terminal.integrated.suggest.suggestOnTriggerCharacters': false, 'terminal.integrated.suggest.runOnEnter': 'never',
    'terminal.integrated.suggest.selectionMode': 'partial', 'terminal.integrated.suggest.windowsExecutableExtensions': {},
    'terminal.integrated.suggest.showStatusBar': true, 'terminal.integrated.suggest.cdPath': 'absolute',
    'terminal.integrated.suggest.inlineSuggestion': 'alwaysOnTop', 'terminal.integrated.suggest.upArrowNavigatesHistory': true,
    'terminal.integrated.suggest.insertTrailingSpace': false,
    'debug.console.fontFamily': 'default', 'debug.console.fontSize': 12, 'debug.console.lineHeight': 0,
    'notebook.output.fontFamily': '', 'notebook.output.fontSize': 0, 'notebook.output.lineHeight': 0,
    'notebook.markup.fontFamily': '', 'notebook.markup.fontSize': 0, 'notebook.markdown.lineHeight': 0,
    'notebook.lineNumbers': 'off', 'notebook.insertToolbarLocation': 'both', 'notebook.globalToolbar': true,
    'notebook.globalToolbarShowLabel': 'always', 'notebook.experimental.insertToolbarAlignment': 'center',
    'notebook.experimental.openGettingStarted': false,
    'notebook.undoRedoPerCell': true, 'notebook.multiCursor.enabled': false, 'notebook.cellFailureDiagnostics': true, 'notebook.backup.sizeLimit': 10000,
    'notebook.cellToolbarLocation': { default: 'right' }, 'notebook.consolidatedRunButton': false,
    'notebook.navigation.allowNavigateToSurroundingCells': true, 'notebook.scrolling.revealNextCellOnExecute': 'fullCell',
    'notebook.output.textLineLimit': 30, 'notebook.output.scrolling': false, 'notebook.output.wordWrap': false,
    'notebook.output.linkifyFilePaths': true, 'notebook.output.minimalErrorRendering': false,
    'notebook.consolidatedOutputButton': true, 'notebook.displayOrder': [],
    'notebook.variablesView': false, 'notebook.inlineValues': 'off',
    'notebook.confirmDeleteRunningCell': true, 'notebook.cellToolbarVisibility': 'click',
    'notebook.showFoldingControls': 'mouseover', 'notebook.cellFocusIndicator': 'gutter', 'notebook.compactView': true,
    'notebook.dragAndDropEnabled': true, 'notebook.cellExecutionTimeVerbosity': 'default',
    'notebook.diff.enablePreview': true, 'notebook.diff.overviewRuler': false,
    'notebook.diff.ignoreMetadata': false, 'notebook.diff.ignoreOutputs': false, 'notebook.diff.experimental.toggleInline': false,
    'notebook.outline.showMarkdownHeadersOnly': true, 'notebook.outline.showCodeCells': false,
    'notebook.outline.showCodeCellSymbols': true, 'notebook.breadcrumbs.showCodeCells': true,
    'notebook.gotoSymbols.showAllSymbols': true, 'notebook.stickyScroll.enabled': false, 'notebook.stickyScroll.mode': 'indented',
    'notebook.defaultFormatter': null, 'notebook.formatOnSave.enabled': false, 'notebook.formatOnCellExecution': false,
    'notebook.insertFinalNewline': false, 'notebook.codeActionsOnSave': {}, 'notebook.editorOptionsCustomizations': {},
    'interactiveWindow.alwaysScrollOnNewCell': true, 'interactiveWindow.promptToSaveOnClose': false,
    'interactiveWindow.executeWithShiftEnter': false, 'interactiveWindow.showExecutionHint': true,
    'interactiveWindow.collapseCellInputCode': 'fromEditor',
    'notebook.find.filters': { markupSource: true, markupPreview: true, codeSource: true, codeOutput: true },
    'scm.inputFontFamily': 'default', 'scm.inputFontSize': 13,
    'scm.diffDecorations': 'all', 'scm.diffDecorationsGutterWidth': 3, 'scm.diffDecorationsGutterVisibility': 'always',
    'scm.diffDecorationsGutterAction': 'diff', 'scm.diffDecorationsGutterPattern': { added: false, modified: true },
    'scm.diffDecorationsIgnoreTrimWhitespace': 'false',
    'scm.defaultViewMode': 'list', 'scm.defaultViewSortKey': 'path', 'scm.compactFolders': true, 'scm.autoReveal': true,
    'scm.alwaysShowActions': false, 'scm.alwaysShowRepositories': false, 'scm.countBadge': 'all', 'scm.providerCountBadge': 'hidden',
    'scm.showActionButton': true, 'scm.showInputActionButton': true, 'scm.inputMinLineCount': 1, 'scm.inputMaxLineCount': 10,
    'scm.repositories.sortOrder': 'discovery time', 'scm.repositories.selectionMode': 'multiple', 'scm.repositories.visible': 10, 'scm.repositories.explorer': false,
    'scm.graph.pageOnScroll': true, 'scm.graph.pageSize': 50, 'scm.graph.badges': 'filter',
    'scm.graph.showIncomingChanges': true, 'scm.graph.showOutgoingChanges': true,
    'scm.workingSets.enabled': false, 'scm.workingSets.default': 'current',
    'git.enabled': true, 'git.path': null, 'git.autorefresh': true, 'git.decorations.enabled': true,
    'git.defaultBranchName': 'main', 'git.defaultCloneDirectory': null, 'git.openAfterClone': 'prompt',
    'git.autoRepositoryDetection': true, 'git.repositoryScanMaxDepth': 1, 'git.repositoryScanIgnoredFolders': ['node_modules'],
    'git.scanRepositories': [], 'git.worktreeIncludeFiles': [], 'git.worktreeSymlinkFolders': [], 'git.ignoredRepositories': [], 'git.detectSubmodules': true, 'git.detectSubmodulesLimit': 10, 'git.ignoreSubmodules': false,
    'git.detectWorktrees': false, 'git.detectWorktreesLimit': 50, 'git.openRepositoryInParentFolders': 'prompt',
    'git.useEditorAsCommitInput': true, 'git.verboseCommit': false, 'git.useIntegratedAskPass': true,
    'git.terminalAuthentication': true, 'git.terminalGitEditor': false,
    'git.untrackedChanges': 'mixed', 'git.countBadge': 'all', 'git.openDiffOnClick': true, 'git.mergeEditor': true, 'git.showInlineOpenFileAction': true,
    'git.alwaysShowStagedChangesResourceGroup': false, 'git.showCommitInput': true, 'git.closeDiffOnOperation': false,
    'git.enableSmartCommit': false, 'git.smartCommitChanges': 'all', 'git.suggestSmartCommit': true,
    'git.promptToSaveFilesBeforeCommit': 'always', 'git.postCommitCommand': 'none', 'git.rememberPostCommitCommand': false,
    'git.confirmSync': true, 'git.enableCommitSigning': false, 'git.alwaysSignOff': false, 'git.requireGitUserConfig': true,
    'git.allowNoVerifyCommit': false, 'git.confirmNoVerifyCommit': true, 'git.confirmEmptyCommits': true,
    'git.diagnosticsCommitHook.enabled': false, 'git.diagnosticsCommitHook.sources': { '*': 'error' },
    'git.inputValidation': false, 'git.inputValidationLength': 72, 'git.inputValidationSubjectLength': 50,
    'git.discardUntrackedChangesToTrash': true,
    'git.checkoutType': ['local', 'remote', 'tags'], 'git.branchSortOrder': 'committerdate', 'git.showReferenceDetails': true,
    'git.commitShortHashLength': 7, 'git.pullBeforeCheckout': false, 'git.branchPrefix': '', 'git.branchValidationRegex': '',
    'git.branchWhitespaceChar': '-', 'git.branchRandomName.enable': false,
    'git.branchRandomName.dictionary': ['adjectives', 'animals'], 'git.pruneOnFetch': false, 'git.fetchOnPull': false,
    'git.pullTags': true, 'git.replaceTagsWhenPull': false, 'git.autoStash': false, 'git.ignoreRebaseWarning': false,
    'git.rebaseWhenSync': false, 'git.followTagsWhenSync': false, 'git.showPushSuccessNotification': false,
    'git.allowForcePush': false, 'git.confirmForcePush': true, 'git.useForcePushWithLease': true, 'git.useForcePushIfIncludes': true,
    'git.promptToSaveFilesBeforeStash': 'always', 'git.useCommitInputAsStashMessage': false, 'git.autofetch': false,
    'git.autofetchPeriod': 180, 'git.branchProtection': [], 'git.branchProtectionPrompt': 'alwaysPrompt',
    'git.statusLimit': 10000, 'git.ignoreLimitWarning': false, 'git.similarityThreshold': 50, 'git.optimisticUpdate': true,
    'git.showProgress': true, 'git.supportCancellation': false, 'git.commandsToLog': [],
    'git.timeline.date': 'committed', 'git.timeline.showAuthor': true, 'git.timeline.showUncommitted': false,
    'git.enableStatusBarSync': true, 'git.showActionButton': { commit: true, publish: true, sync: true },
  });
  for (const name of ['positionHasError', 'positionHasWarning', 'lineHasError', 'lineHasWarning', 'lineHasFoldedArea',
    'lineHasBreakpoint', 'terminalQuickFix', 'onDebugBreak', 'taskCompleted', 'taskFailed', 'terminalCommandFailed',
    'terminalCommandSucceeded', 'terminalBell', 'notebookCellCompleted', 'notebookCellFailed', 'clear', 'noInlayHints',
    'nextEditSuggestion']) {
    defaults['accessibility.signals.' + name] = { sound: 'auto', announcement: 'auto' };
  }
  for (const name of ['lineHasInlineSuggestion', 'diffLineInserted', 'diffLineDeleted', 'diffLineModified',
    'codeActionTriggered', 'codeActionApplied']) {
    defaults['accessibility.signals.' + name] = { sound: 'auto' };
  }
  defaults['accessibility.signals.progress'] = { sound: 'auto', announcement: 'off' };
  for (const name of ['save', 'format']) defaults['accessibility.signals.' + name] = { sound: 'never', announcement: 'never' };
  defaults['accessibility.signalOptions.volume'] = 70;
  defaults['accessibility.signalOptions.debouncePositionChanges'] = false;
  for (const name of ['general', 'errorAtPosition', 'warningAtPosition']) {
    defaults['accessibility.signalOptions.experimental.delays.' + name] = {};
  }
  defaults['editor.accessibilitySupport'] = 'auto';
  for (const name of ['terminal', 'diffEditor', 'diffEditorActive', 'inlineCompletions', 'keybindingsEditor', 'walkthrough', 'notebook', 'replEditor',
    'hover', 'notification', 'comments', 'debug', 'sourceControl', 'multiDiffEditorFileList', 'find', 'emptyEditorHint', 'releaseNotes']) {
    defaults['accessibility.verbosity.' + name] = true;
  }
  defaults['accessibility.voice.speechLanguage'] = 'auto';
  defaults['accessibility.voice.speechTimeout'] = 0;
  defaults['accessibility.voice.ignoreCodeBlocks'] = false;
  defaults['accessibility.accessibleView.closeOnKeyPress'] = true;
  defaults['accessibility.replEditor.readLastExecutionOutput'] = true;
  defaults['accessibility.replEditor.autoFocusReplExecution'] = 'input';
  defaults['accessibility.hideAccessibleView'] = false;
  defaults['accessibility.dimUnfocused.enabled'] = false;
  defaults['accessibility.dimUnfocused.opacity'] = 0.75;
  defaults['accessibility.underlineLinks'] = false;
  defaults['accessibility.windowTitleOptimized'] = true;
  defaults['accessibility.debugWatchVariableAnnouncements'] = true;
  defaults['editor.ariaLabel'] = '';
  defaults['terminal.integrated.accessibleViewPreserveCursorPosition'] = false;
  defaults['terminal.integrated.accessibleViewFocusOnCommandExecution'] = false;
  defaults['editor.screenReaderAnnounceInlineSuggestion'] = true;
  defaults['editor.guides.indentation'] = true;
  defaults['editor.stickyScroll.enabled'] = true;
  defaults['editor.stickyScroll.defaultModel'] = 'outlineModel';
  defaults['editor.stickyScroll.maxLineCount'] = 5;
  defaults['editor.stickyScroll.scrollWithEditor'] = true;
  const saving = {
    'files.autoSave': 'off', 'files.autoSaveDelay': 1000, 'files.autoSaveWorkspaceFilesOnly': false,
    'files.autoSaveWhenNoErrors': false, 'files.trimTrailingWhitespace': false,
    'files.trimTrailingWhitespaceInRegexAndStrings': true, 'files.insertFinalNewline': false,
    'files.trimFinalNewlines': false, 'files.saveConflictResolution': 'askUser', 'files.readonlyInclude': {},
    'files.readonlyExclude': {}, 'files.readonlyFromPermissions': false, 'editor.formatOnSave': false,
    'files.restoreUndoStack': true, 'workbench.editorLargeFileConfirmation': 1024,
    'workbench.editor.defaultBinaryEditor': '', 'workbench.editorAssociations': {},
    'files.simpleDialog.enable': false, 'files.simpleDialog.selectInitialPath': 'auto', 'files.watcherInclude': [],
    'files.watcherExclude': Object.fromEntries(['', '*/'].flatMap(start =>
      ['.git/objects', '.git/subtree-cache', '.hg/store'].map(folder => [`${start}${folder}/**`, true]))),
    'editor.formatOnSaveMode': 'file', 'editor.defaultFormatter': null, 'editor.defaultFoldingRangeProvider': null, 'editor.codeActionsOnSave': {},
    'workbench.diffEditorAssociations': {}, 'imageCarousel.explorerContextMenu.enabled': true,
    'mediaPreview.video.autoPlay': false, 'mediaPreview.video.loop': false,
  };
  Object.assign(defaults, saving);
  defaults['files.participants.timeout'] = 60000;
  defaults['files.refactoring.autoSave'] = true;
  defaults['editor.rename.enablePreview'] = true;
  defaults['editor.codeActions.triggerOnFocusChange'] = false;
  const minimap = { enabled: true, side: 'right', size: 'proportional', showSlider: 'mouseover',
    renderCharacters: true, scale: 1, maxColumn: 120, autohide: 'none', showRegionSectionHeaders: true,
    showMarkSectionHeaders: true, markSectionHeaderRegex: '\\bMARK:\\s*(?<separator>-?)\\s*(?<label>.*)$',
    sectionHeaderFontSize: 9, sectionHeaderLetterSpacing: 1 };
  defaults['workbench.editor.empty.hint'] = 'text';
  defaults['workbench.settings.editor'] = 'ui';
  for (const key of ['openDefaultSettings', 'useSplitJSON', 'openDefaultKeybindings', 'alwaysShowAdvancedSettings'])
    defaults['workbench.settings.' + key] = false;
  for (const [key, value] of Object.entries(minimap)) defaults['editor.minimap.' + key] = value;
  const brackets = { matchBrackets: 'always', 'bracketPairColorization.enabled': true,
    'bracketPairColorization.independentColorPoolPerBracketType': false, 'guides.bracketPairs': false,
    'guides.bracketPairsHorizontal': 'active', 'guides.highlightActiveBracketPair': true,
    'language.brackets': null, 'language.colorizedBracketPairs': null };
  for (const [key, value] of Object.entries(brackets)) defaults['editor.' + key] = value;
  defaults['editor.guides.highlightActiveIndentation'] = true;
  defaults['editor.letterSpacing'] = 0;
  defaults['editor.lineHeight'] = 0;
  defaults['editor.lineNumbers'] = 'on';
  defaults['editor.occurrencesHighlight'] = 'singleFile';
  defaults['editor.occurrencesHighlightDelay'] = 0;
  defaults['editor.occurrencesHighlightFromAllProviders'] = false;
  defaults['editor.renderWhitespace'] = 'selection';
  defaults['editor.rulers'] = [];
  defaults['editor.wordSeparators'] = USUAL_WORD_SEPARATORS;
  defaults['editor.tabSize'] = 4;
  defaults['editor.insertSpaces'] = true;
  const suggesting = {
    quickSuggestions: { other: 'offWhenInlineCompletions', comments: 'off', strings: 'off' }, quickSuggestionsDelay: 10,
    suggestOnTriggerCharacters: true, acceptSuggestionOnEnter: 'on', acceptSuggestionOnCommitCharacter: true,
    suggestSelection: 'first', suggestFontSize: 0, suggestLineHeight: 0, tabCompletion: 'off', snippetSuggestions: 'inline',
    'snippets.codeActions.enabled': true,
    wordBasedSuggestions: 'offWithInlineSuggestions', 'parameterHints.enabled': true, 'parameterHints.cycle': true,
    'inlineSuggest.enabled': true, 'inlineSuggest.showToolbar': 'onHover', 'inlineSuggest.suppressSuggestions': false,
    'inlineSuggest.minShowDelay': 0, 'inlineSuggest.suppressInSnippetMode': true,
    'inlineSuggest.experimental.suppressInlineSuggestions': '', 'inlineSuggest.experimental.showOnSuggestConflict': 'never',
    'inlineSuggest.edits.allowCodeShifting': 'always', 'inlineSuggest.edits.renderSideBySide': 'auto', 'inlineSuggest.edits.showCollapsed': false,
    'inlineSuggest.edits.showLongDistanceHint': true, 'inlineSuggest.edits.longDistanceHintContextLineCount': 0,
    'inlineSuggest.syntaxHighlightingEnabled': true, 'inlineSuggest.fontFamily': 'default', 'inlineSuggest.triggerCommandOnProviderChange': false,
    'dropIntoEditor.enabled': true, 'dropIntoEditor.showDropSelector': 'afterDrop', 'dropIntoEditor.preferences': [],
    'pasteAs.enabled': true, 'pasteAs.showPasteSelector': 'afterPaste', 'pasteAs.preferences': [],
    'suggest.insertMode': 'insert', 'suggest.filterGraceful': true, 'suggest.matchOnWordStartOnly': true,
    'suggest.localityBonus': false, 'suggest.selectionMode': 'always', 'suggest.shareSuggestSelections': false,
    'suggest.snippetsPreventQuickSuggestions': false, 'suggest.reopenOnDelete': false, 'suggest.preview': false,
    'suggest.showIcons': true, 'suggest.showStatusBar': false, 'suggest.showInlineDetails': true,
    'suggest.fitWidthToDetails': false, 'suggest.showDeprecated': true,
    ...Object.fromEntries(kindSettings.map(name => ['suggest.' + name, true])),
  };
  for (const [key, value] of Object.entries(suggesting)) defaults['editor.' + key] = value;
  const hovering = {
    'hover.enabled': 'on', 'hover.delay': 300, 'hover.hidingDelay': 300, 'hover.sticky': true, 'hover.above': true,
    'hover.showLongLineWarning': true, 'lightbulb.enabled': 'onCode',
    'codeActionWidget.showHeaders': true, 'codeActionWidget.includeNearbyQuickFixes': true,
    'inlayHints.maximumLength': 43, 'inlayHints.padding': false, 'inlayHints.fontSize': 0, 'inlayHints.fontFamily': '',
    colorDecorators: true, colorDecoratorsActivatedOn: 'clickAndHover', colorDecoratorsLimit: 500, defaultColorDecorators: 'auto',
  };
  for (const [key, value] of Object.entries(hovering)) defaults['editor.' + key] = value;
  defaults['testing.automaticallyOpenTestResults'] = 'openOnTestStart';
  defaults['testing.automaticallyOpenPeekView'] = 'never';
  defaults['testing.automaticallyOpenPeekViewDuringAutoRun'] = false;
  defaults['testing.resultsView.layout'] = 'treeRight';
  defaults['testing.gutterEnabled'] = true;
  defaults['testing.defaultGutterClickAction'] = 'run';
  defaults['testing.showAllMessages'] = false;
  defaults['testing.countBadge'] = 'failed';
  defaults['testing.followRunningTest'] = false;
  defaults['testing.alwaysRevealTestOnStateChange'] = false;
  defaults['testing.saveBeforeTest'] = true;
  const comments = {
    openPanel: 'openOnSessionStartWithComments', openView: 'firstFile', useRelativeTime: true, visible: true,
    maxHeight: true, collapseOnResolve: true, 'thread.confirmOnCollapse': 'whenHasUnsubmittedComments',
    'thread.experimental.style': 'inline',
  };
  for (const [key, value] of Object.entries(comments)) defaults['comments.' + key] = value;
  defaults['testing.showCoverageInExplorer'] = true;
  defaults['testing.displayedCoveragePercent'] = 'totalCoverage';
  defaults['testing.coverageBarThresholds'] = { red: 0, yellow: 60, green: 90 };
  defaults['testing.coverageToolbarEnabled'] = false;
  defaults['testing.coverageMinimapEnabled'] = true;
  defaults['debug.inlineValues'] = 'auto';
  defaults['debug.internalConsoleOptions'] = 'openOnFirstSessionStart';
  defaults['debug.openDebug'] = 'openOnDebugBreak';
  defaults['debug.toolBarLocation'] = 'floating';
  defaults['debug.showInStatusBar'] = 'onFirstSessionStart';
  defaults['debug.enableStatusBarColor'] = true;
  defaults['debug.console.closeOnEnd'] = false;
  defaults['debug.console.wordWrap'] = true;
  defaults['debug.console.historySuggestions'] = true;
  defaults['debug.console.collapseIdenticalLines'] = true;
  defaults['debug.console.acceptSuggestionOnEnter'] = 'off';
  defaults['debug.console.maximumLines'] = 10000;
  defaults['debug.allowBreakpointsEverywhere'] = false;
  defaults['debug.showVariableTypes'] = false;
  defaults['debug.autoExpandLazyVariables'] = 'auto';
  defaults['debug.gutterMiddleClickAction'] = 'logpoint';
  defaults['debug.breakpointsView.presentation'] = 'list';
  defaults['debug.disassemblyView.showSourceCode'] = true;
  defaults['debug.showSubSessionsInToolBar'] = false;
  defaults['debug.hideLauncherWhileDebugging'] = false;
  defaults['debug.terminal.clearBeforeReusing'] = false;
  defaults['debug.showBreakpointsInOverviewRuler'] = false;
  defaults['debug.showInlineBreakpointCandidates'] = true;
  defaults['debug.focusWindowOnBreak'] = true;
  defaults['debug.focusEditorOnBreak'] = true;
  defaults['debug.openExplorerOnEnd'] = false;
  defaults['debug.closeReadonlyTabsOnEnd'] = false;
  defaults['debug.onTaskErrors'] = 'prompt';
  defaults['debug.hideSlowPreLaunchWarning'] = false;
  defaults['debug.saveBeforeStart'] = 'allEditorsInActiveGroup';
  defaults['debug.confirmOnExit'] = 'never';
  Object.assign(defaults, taskDefaults, languageDefaults);
  const languages = new Set(builtinModes.map(mode => mode.id));
  for (const { description: { contributes } } of extensions) {
    for (const lang of many(contributes?.languages)) languages.add(lang.id);
  }
  Object.assign(defaults, networkDefaults);
  const registry = settingRegistry(extensions.map(entry => entry.description), defaults);

  const dataDir = resolve(process.env.CODE_GPUI_DATA_DIR || join(homedir(), '.code-gpui'));
  const layout = workspaceLayout(workspace);
  const provided = !layout.configuration && mode.folders?.map(({ uri }) => uri);
  const id = mode.layout ? hash(mode.layout.file ?? JSON.stringify(mode.layout.folders.map(({ uri }) => uri))) : mode.folder ? hash(mode.folder.uri) : provided?.length ? hash(provided.length === 1 ? provided[0] : JSON.stringify(provided)) : hasWorkspace(layout) ? hash(layout.configuration?.fsPath ?? (layout.all.length === 1
    ? workspace : JSON.stringify(layout.all.map(({ uri }) => uri.scheme === 'file' ? uri.fsPath : uri.toString())))) : 'empty-window';
  const storage = join(dataDir, 'state', id);
  const global = sharedState(dataDir, process.env.CODE_GPUI_USER_STATE);
  for (const path of [storage, global]) mkdirSync(path, { recursive: true, mode: 0o700 });
  const levels = logLevels(dataDir);
  const logs = process.env.CODE_GPUI_LOGS_DIR || join(dataDir, 'logs', id);
  const stateFile = (shared, extension) => join(shared ? global : storage, hash(extension) + '.json');
  const everything = { ...registry.usual, ...defaults };
  const newDefaults = () => changedDefaults([messageDefaults, ...extensions.map(({ description: { name, contributes }, info: { name: title } }) =>
    ({ name, title, contributes }))], everything, registry.scopeOf);
  const { changed: settingDefaults, sources: defaultSources } = newDefaults();
  Object.assign(defaults, settingDefaults);
  const settings = createSettings(layout, dataDir, { ...everything, ...settingDefaults }, {
    ...registry, userFile: process.env.CODE_GPUI_USER_SETTINGS, userTasks: userTasks(dataDir),
  }, report, mode);
  const allExtensions = extensions.map(entry => entry.description);
  const far = new Map(extensions.filter(entry => entry.far).map(entry => [entry.info.id.toLowerCase(), entry.far]));
  const { service: storageService, profile: profileStorage, follow, add: addStorage } = createStorage(stateFile, allExtensions);
  const views = new Map(extensions.flatMap(entry => [...entry.views]));
  const containers = new Map(extensions.flatMap(entry => [...entry.containers].map(([id, container]) =>
    [id, { ...container, art: artwork(container.icon, entry.rootIndex) }])));
  const help = remoteHelp(allExtensions);
  const remote = addRemoteExplorer(views, help);
  if (remote) containers.set(remote[0], { ...remote[1], art: artwork(remote[1].icon) });
  const owners = new Map(extensions.flatMap(entry => Array.from(entry.views.values(), view => [view, entry])));
  function place(view) {
    const container = containers.get(view.container);
    view.containerWhen = container?.when;
    if (container?.location === 'secondarySidebar') view.secondary = true;
    if (container?.location === 'panel') view.below = true;
    // A name that nobody knows means Explorer.
    const own = container ? undefined : ownContainers.get(view.container) ?? ownContainers.get('explorer');
    view.place = container?.id ?? own;
    // These start closed below the content of Code itself.
    if (own && own !== ownContainers.get('test')) view.collapsed = true;
    view.art = artwork(view.icon, owners.get(view)?.rootIndex);
  }
  views.forEach(place);
  const modes = registerModes(allExtensions, settings.configuration, languages, report);
  const info = extensions.filter(entry => !entry.description.isBuiltin).map(entry => entry.info);
  const editorsOf = entry => entry.customEditors.map(editor => ({ ...editor, from: entry.description.isBuiltin ? undefined : entry.info.name }));
  const customEditors = extensions.flatMap(editorsOf), welcome = extensions.flatMap(entry => entry.welcome), guides = extensions.flatMap(entry => entry.guides);
  const listed = ({ id, title, art, location }) => ({ id, title, art, location });
  const containerList = Array.from(containers.values(), listed);
  const sources = extensions.map(({ description, label }) => ({ description, label }));

  /**
   * Extensions that come while the others run. Everything that the host has
   * from their manifests goes into the same lists as at the start. Without
   * `added` they can only start together with all others. `ids` are those that
   * were turned off until now.
   */
  async function add(roots, ids = []) {
    if (!mode.trusted || chosen || mode.far) return { reason: 'the folder' };
    const arrived = [], keyOf = item => item.info.id.toLowerCase();
    for (const root of roots) arrived.push(await loadExtension(root, appLanguage, packs));
    const turned = new Set(ids.map(id => id.toLowerCase()));
    for (const id of turned) {
      const item = candidates.find(item => keyOf(item) === id);
      if (!disabled.includes(id) || !item || item.description.isBuiltin) return { reason: id + ' is no installed extension that is off' };
    }
    const stillOff = disabled.filter(id => !turned.has(id));
    const stays = findBlocked(stillOff, [...candidates, ...arrived]);
    const woken = candidates.filter(item => blocked.has(keyOf(item)) && !stays.has(keyOf(item)) && !kept.get(keyOf(item))?.off);
    const known = new Set([...candidates, ...both, ...arrived].map(keyOf));
    if (known.size !== candidates.length + both.length + arrived.length) return { reason: 'another version' };
    const now = uselessDebuggers([...known].filter(id => !stillOff.includes(id)));
    if (now.join() !== useless.join()) return { reason: 'another debugger' };
    const affinity = settings.configuration.userLocal.getValue('extensions.experimental.affinity');
    const added = [...woken, ...arrived];
    for (const { description, info } of added) {
      const reason = stays.has(info.id.toLowerCase()) ? 'a disabled dependency' : waitsForRestart(description, { affinity });
      if (reason) return { reason: info.id + ' has ' + reason };
    }
    disabled = stillOff;
    blocked = stays;
    inactive.splice(0, inactive.length, ...inactive.filter(({ id }) => !woken.some(({ info }) => info.id === id))
      .map(item => ({ ...item, blockedBy: stays.get(item.id.toLowerCase()) })));
    for (const item of arrived) {
      item.info.root = nextRoot++;
      candidates.push(item);
    }
    for (const item of added) {
      item.rootIndex = activeRoot++;
      activationEvents[item.info.id.toLowerCase()] = item.events;
      extensions.push(item);
      allExtensions.push(item.description);
      info.push(item.info);
      sources.push({ description: item.description, label: item.label });
      customEditors.push(...editorsOf(item));
      welcome.push(...item.welcome);
      guides.push(...item.guides);
      for (const lang of many(item.description.contributes?.languages)) languages.add(lang.id);
    }
    const icons = nameActions();
    for (const entry of added) for (const [id, container] of entry.containers) {
      const own = { ...container, art: artwork(container.icon, entry.rootIndex) };
      containers.set(id, own);
      containerList.push(listed(own));
    }
    for (const entry of added) for (const [id, view] of entry.views) {
      owners.set(view, entry);
      views.set(id, view);
      place(view);
    }
    const list = added.map(({ description }) => description);
    for (const key of registry.add(list)) everything[key] = defaults[key];
    const { changed, sources: defaultSources } = newDefaults();
    Object.assign(defaults, changed);
    addStorage(list);
    modes.push(...registerModes(list, settings.configuration, languages, report));
    return { added, list, icons, settingDefaults: changed, defaultSources, preferences: collectSettings(extensions, defaults),
      defaults: { ...everything, ...changed } };
  }

  return {
    add,
    // Only user extensions participate in install validation and the session list.
    inactive, far, info,
    builtins: [...extensions.filter(entry => entry.description.isBuiltin), ...off]
      .map(entry => ({ ...entry.info, commands: [], path: entry.description.extensionLocation.fsPath })),
    builtinCommands: [...extensions.filter(entry => entry.description.isBuiltin).flatMap(entry => entry.info.commands), ...remoteCommands(views)],
    customEditors, views, containers: containerList, remoteHelp: help, welcome, guides,
    viewActions, icons,
    languages, modes,
    schemaSources: { extensions: sources, defaults, languages, home: dataDir },
    configuration: settings.configuration, settings, settingDefaults, defaultSources, preferences: collectSettings(extensions, defaults),
    storage: storageService, profileStorage, followStorage: changed => follow(global, changed), dataDir,
    init: {
      version: CODE_OSS_VERSION, quality: 'stable', parentPid: process.ppid,
      environment: {
        appName: 'Code GPUI', appHost: 'desktop', appLanguage, appUriScheme: 'code-gpui',
        appRoot: URI.file(import.meta.dirname), ...environment,
        isExtensionTelemetryLoggingOnly: true, extensionLogLevel: levels.extensions,
        globalStorageHome: URI.file(join(dataDir, 'globalStorage')),
        workspaceStorageHome: URI.file(join(dataDir, 'workspaceStorage')),
      },
      workspace: { id, ...layout },
      extensions: {
        versionId: 1, allExtensions, activationEvents,
        myExtensions: allExtensions.map(ext => ext.identifier),
      },
      telemetryInfo: identity(dataDir),
      logLevel: levels.base, loggers: [], logsLocation: URI.file(logs),
      autoStart: true, remote: { isRemote: false, connectionData: null },
      consoleForward, uiKind: 1,
    },
  };
}
