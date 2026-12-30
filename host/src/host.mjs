// Both ends of the private, versioned Code - OSS RPC channel run in this
// process. The native workbench only needs the small JSON protocol below.
import './code-cache.mjs';
import 'vs/workbench/api/common/extHost.common.services.js';
import 'vs/workbench/api/node/extHost.node.services.js';
import { ExtHostApiCommands } from 'vs/workbench/api/common/extHostApiCommands.js';
import { ExtensionHostMain } from 'vs/workbench/api/common/extensionHostMain.js';
import { RPCProtocol } from 'vs/workbench/services/extensions/common/rpcProtocol.js';
import { Emitter } from 'vs/base/common/event.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isCancellationError } from 'vs/base/common/errors.js';
import { answerBackup } from './apart/backups.mjs';
import { createHosts } from './apart/hosts.mjs';
import { placeExtensions } from './apart/places.mjs';
import { own } from './apart/role.mjs';
import { serve } from './apart/serve.mjs';
import { shareRules } from './apart/shared.mjs';
import { createBrowserNetwork } from './browser-network.mjs';
import { createTunnels } from './tunnels.mjs';
import { createManagedSockets, checkManaged } from './managed-sockets.mjs';
import { say } from './words.mjs';
import { createWorkspaceFolders } from './workspace-folders.mjs';
import { URI } from 'vs/base/common/uri.js';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { existsSync, promises as fs } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { canShare, createShare, shareCommand } from './share.mjs';
import { createProfiles } from './profiles.mjs';
import { createUriOpeners } from './uri-openers.mjs';
import { createOpenUrl, openUrl } from './open-url.mjs';
import { createFileChoice, resetChoice } from './file-choice.mjs';
import { createEditorInsets } from './editor-insets.mjs';
import { createSearch } from './search/index.mjs';
import { createMounts } from './mounts.mjs';
import { farSettings, ownSettings } from './remote/settings.mjs';
import { isOnDisk, providedWorkspace, sharedWorkspace, wholeWorkspace } from './workspace.mjs';
import { pickWorkspaceFolder } from './workspace-pick.mjs';
import { createFileDecorations } from './file-decorations.mjs';
import { createWatchers, fileOperation } from './watchers.mjs';
import { createLanguageModelTools } from './language-model-tools.mjs';
import { createTitleVariables } from './title-variables.mjs';
import { createSpeech } from './speech.mjs';
import { createMcp } from './mcp/index.mjs';
import { createSemanticSearch, semanticCommand } from './search/semantic.mjs';
import { createEmbeddings, compareEmbeddings } from './embeddings.mjs';
import { createRelated, searchRelated } from './related.mjs';
import { createLanguageModels } from './language-models.mjs';
import { createAccounts } from './accounts.mjs';
import { createAccountStore } from './account-store.mjs';
import { movementCommands, moveCursor } from './cursor-move.mjs';
import { foldingArguments, foldingCommands } from './folding.mjs';
import { hierarchyCommands } from './hierarchies.mjs';
import { createMenus } from './menus.mjs';
import { createPlaceMenus } from './place-menus.mjs';
import { createSchemas } from './schemas.mjs';
import { createWaker } from './arrivals.mjs';
import { createScriptDebugger, needsScriptDebugger, lendTabs } from './script-debugger.mjs';
import { createThemes } from './themes.mjs';
import { createWordSegments } from './word-segments.mjs';
import { createTabs } from './tabs.mjs';
import { createBrowserTabs } from './browser-tabs.mjs';
import { createDataChannels } from './data-channels.mjs';
import { createDiff } from './diff.mjs';
import { createMultiDiff } from './multi-diff.mjs';
import { createDownloads } from './download.mjs';
import { createDocumentDiff } from './structural-diff.mjs';
import { setup } from './extensions.mjs';
import { guardExit, inspected, printed, silence, testing as runTests } from './development.mjs';
import { catchErrors, createExtensionRuntime } from './extension-runtime.mjs';
import { createProfiler } from './profiler.mjs';
import { systemInfo } from './system-info.mjs';
import { createLocalization, hostLanguage } from './localization.mjs';
import { createLanguageStatus } from './language-status.mjs';
import { createPower } from './power.mjs';
import { createMetered } from './metered.mjs';
import { createWorkspaceIdentity } from './workspace-identity.mjs';
import { workspaceTrust } from './workspace-trust.mjs';
import { workspaceNetwork } from './network.mjs';
import { withSignIns } from './proxy-auth.mjs';
import { createEditorCommands, editorCommands, editorTarget } from './editor-commands.mjs';
import { createTyping } from './typing.mjs';
import { nativeCommands } from './native-commands.mjs';
import { createExtensionRequests } from './extension-requests.mjs';
import { hideNavigator } from './navigator.mjs';
import { resetsContainer } from './view-commands.mjs';
import { workspaceSaves } from './workspace-save.mjs';
import { workspaceEncodings } from './workspace-encodings.mjs';
import { placeOf } from './document-links.mjs';
import { createDocumentTexts } from './document-texts.mjs';
import { createDocuments, filePath } from './documents.mjs';
import { createResourceLabels } from './resource-labels.mjs';
import { createRemoteExplorer } from './remote/explorer.mjs';
import { createRemoteHelp } from './remote/explorer-help.mjs';
import { createFolderNames } from './remote/folder-names.mjs';
import { transformPlaceholders } from './snippet-transforms.mjs';
import { createSnippetFiles } from './snippet-files.mjs';
import { createSnippetMemory } from './snippet-memory.mjs';
import { sharedState } from './extension-storage.mjs';
import { createPageMenus } from './page-menus.mjs';
import languageSnippets from './language-snippets.json' with { type: 'json' };
import { associate } from './modes.mjs';
import { createTimeline, timelineCommands } from './timeline.mjs';
import { createTrees } from './trees.mjs';
import { richTips } from './rich-tips.mjs';
import { createCustomEditors, editorTypes } from './custom-editors.mjs';
import { createNotebooks } from './notebooks.mjs';
import { isCell } from './cell-texts.mjs';
import { fileUri, isUntitled, keyOf } from './texts.mjs';
import { createTerminals } from './terminals.mjs';
import { terminalRows } from './terminal-rows.mjs';
import { createLanguageSyntax } from './comments.mjs';
import { createLanguageLookup } from './language-lookup.mjs';
import { createReviewComments } from './review-comments.mjs';
import { RUN, runCommands } from './run-commands.mjs';
import { createGitExtension } from './git-extension.mjs';
import { extensionRows } from './extension-rows.mjs';
import { gitRows } from './git-rows.mjs';
import { graphRows } from './graph-rows.mjs';
import { plainRows } from './plain-rows.mjs';
import { portRows } from './port-rows.mjs';
import { createInputResolver, lastAnswers } from './configuration-inputs.mjs';
import { createTasks } from './tasks/index.mjs';
import { recentTasks } from './tasks/recent.mjs';
import { userTasks } from './standalone-settings.mjs';
import { createScm } from './scm.mjs';
import { createTesting } from './testing.mjs';
import { testingProfileCommands } from './testing-profiles.mjs';
import { createDebug } from './debug/index.mjs';
import { askWindow } from './debug/process-tree.mjs';
import { outputCommands, showsChannel } from './output.mjs';
import { createUI } from './ui.mjs';
import { sendPart } from './whole-edits.mjs';
import { localProgressId } from './ui-native.mjs';
import { openWelcomeLink } from './views-welcome.mjs';
import { createWalkthroughs } from './walkthroughs.mjs';
import { windowCommands } from './window-commands.mjs';
import { GO, locationCommands, showLocations } from './locations.mjs';
import { createGate, readMode } from './restricted.mjs';
import { createAuthority } from './remote/authorities.mjs';
import { createLogger, createThere, original } from './remote/extensions.mjs';
import { createGitThere, isOwnCommand, runsGit } from './remote/git.mjs';
import { withOwnAddresses } from './remote/pages.mjs';
import { createPipes } from './remote/pipes.mjs';
import { createPortsThere } from './remote/ports.mjs';
import { usualShell, workspaceThere } from './remote/starts.mjs';

// The same file is also the program of the extension hosts beside this one.
if (own) await serve();

// The upstream console forwarder replaces both stream.write methods. Preserve
// the actual pipes first, and reserve stdout exclusively for framed messages.
const write = process.stdout.write.bind(process.stdout);
const stderr = process.stderr.write.bind(process.stderr);
const exit = process.exit.bind(process);
process.stdout.write = stderr;
const send = message => write(JSON.stringify(message) + '\n');
// Complete after previously queued frames have left Node's stream buffer.
// An empty write adds no JSON frame and never emits an extra redraw.
const flushOutput = () => new Promise((resolve, reject) => write('', error => error ? reject(error) : resolve()));
const log = text => stderr(String(text) + '\n');
function report(error) {
  // For example the last command of an extension host that has ended.
  if (isCancellationError(error)) return;
  const text = error?.message ?? String(error);
  if (error?.stack) log(error.stack);
  send({ type: 'message', level: 'error', text });
}
process.on('unhandledRejection', error => { if (!isCancellationError(error)) log(error?.stack || error); });

let sequence = 0;
let disconnected = false;
const requests = new Map();
function request(message, token) {
  if (disconnected || token?.isCancellationRequested) return Promise.resolve({ ok: false });
  const requestId = ++sequence;
  return new Promise(resolve => {
    const finish = reply => {
      requests.delete(requestId);
      clearTimeout(timer);
      cancellation?.dispose();
      resolve(reply ?? { ok: false });
    };
    const interactive = ['message', 'saveAsRequest', 'refactorPreview', 'notebookEdits', 'customBackup', 'missingCustomBackup', 'pick', 'codeActionList', 'consent', 'secret', 'taskConfirm', 'debugTerminalReview', 'openExternal', 'extensionUri', 'clipboard', 'fileDialog', 'modalMessage', 'closeTabs', 'workspaceFolders', 'proxySignIn', 'proxyAccount', 'git', 'extensionRequest', 'portInput'];
    const browserPrompt = message.type === 'browserTab' && ['open', 'attach'].includes(message.op);
    const timer = inspected || interactive.includes(message.type) || browserPrompt ? undefined : setTimeout(finish, 30000);
    const cancellation = token?.onCancellationRequested(() => {
      if (message.type === 'pick') send({ type: 'dismissPick', requestId });
      if (message.type === 'portInput') send({ type: 'dismissPortInput', requestId });
      if (message.type === 'debugTerminalReview') send({ type: 'closeDebugTerminal', reviewId: requestId });
      if (message.type === 'taskConfirm') send({ type: 'task', event: { op: 'dismissReview', id: requestId } });
      finish();
    });
    requests.set(requestId, finish);
    sendPart(send, { ...message, requestId });
  });
}

const [workspaceArg, ...roots] = process.argv.slice(2);
if (!workspaceArg) throw new Error('Expected a workspace path followed by extension roots');
const workspace = resolve(workspaceArg);
const mode = readMode(process.env.CODE_GPUI_RESTRICTED);
delete process.env.CODE_GPUI_RESTRICTED;
const { add: addManifests, info, inactive, builtins, builtinCommands, preferences, settingDefaults, defaultSources, schemaSources, views, containers, remoteHelp, welcome, guides, viewActions, icons, customEditors, init, far, configuration, languages, modes, storage, settings, profileStorage, followStorage, dataDir } = await setup(workspace, roots, report, mode);

const toMain = new Emitter();
const toHost = new Emitter();
const rpc = new RPCProtocol({
  onMessage: toMain.event, send: packet => queueMicrotask(() => toHost.fire(packet)),
}, null, null);
const [webWorker, affinity, nodeNavigator] = ['webWorker', 'experimental.affinity', 'supportNodeGlobalNavigator'].map(key =>
  configuration.defaults.merge(configuration.userLocal, configuration.workspace).getValue('extensions.' + key));
const gitThere = createGitThere({ wanted: runsGit(mode), source: join(import.meta.dirname, 'git-there'), authority: mode.remote,
  async call(id, ...args) {
    const there = hosts.there('ExtHostCommands');
    if (!there) throw new Error('The connection ended.');
    return there.$executeContributedCommand(id, ...args);
  }, request, send, log });
const { hosts: places, left: idle } = placeExtensions(init.extensions.allExtensions, { webWorker, affinity, far, runsThere: !!mode.far, own: gitThere.own }, log);
// A connection that ends with this process is no news.
const logger = createLogger(mode.remote, text => { if (!disconnected) log(text); });
const hosts = createHosts({ rpc, places, events: init.extensions.activationEvents, log, answer: (message, reply) => ({
  workbench: () => send(message.message),
  stuck: () => runtime.stuck(message.id, message.took),
  quiet: () => runtime.quiet(message.stack),
  checkpoint: () => answerBackup(message, reply).catch(report),
  decision: () => decide(message),
})[message.type]?.(), ended(host) {
  if (host.adapters.length) debug.lost(host.adapters);
  if (host.reason !== undefined) gitThere.left();
  return runtime.ended(host, () => execute('workbench.action.restartExtensionHost'));
},
  far: { authority: mode.remote, address: () => authority.place(), language: hostLanguage(), logger, takes: gitThere.takes, limit: (name, service) => withOwnAddresses(name, gate.there(name, service.there ?? service)) } });
const ext = hosts.ext;
const gate = createGate(mode, { ext, send, git: runsGit(mode) });
// Those whose tasks, debuggers and the like may start.
const starters = gate.restricted ? [] : init.extensions.allExtensions;
const decide = shareRules(message => hosts.tell(message));
const waker = createWaker({ ext, log, folders: () => init.workspace.folders.map(({ uri }) => uri),
  exists: async uri => existsSync(uri.fsPath), checkExists: (...args) => search.methods.$checkExists(...args) });
const activate = name => {
  waker.note(name);
  return ext.ExtHostExtensionService.$activateByEvent(name, 0);
};
const runtime = createExtensionRuntime({ extensions: [...init.extensions.allExtensions, ...gitThere.own], ext, send, report, hosts, idle,
  ask: (...args) => ui.services.MainThreadMessageService.$showMessage(...args) });
const extensionRequests = createExtensionRequests(request);
if (!nodeNavigator) hideNavigator(log);
const profiler = createProfiler({ extensions: init.extensions.allExtensions, send, log, stuck: runtime.stuck,
  folder: URI.revive(init.logsLocation).fsPath });
const snippetFiles = createSnippetFiles(init.extensions.allExtensions, {
  home: process.env.CODE_GPUI_USER_SNIPPETS || join(dataDir, 'snippets'), folders: () => mode.trusted ? init.workspace.folders.map(folder => folder.uri.fsPath) : [],
  there: () => ({ files: docs.files, folders: mode.trusted || mode.granted ? openWorkspace.folders.filter(folder => !isOnDisk(folder)).map(({ uri }) => uri) : [] }),
}, languageSnippets, createSnippetMemory(join(sharedState(dataDir, process.env.CODE_GPUI_USER_STATE), 'snippets.json')));
const languageStatus = createLanguageStatus({ send, dispatch, execute });
const syntax = await createLanguageSyntax(init.extensions.allExtensions, languages, send, language => lookup.changed(language));
const lookup = createLanguageLookup(syntax, ext.ExtHostLanguageFeatures);
const fileChoice = createFileChoice(join(dataDir, 'state', 'global', 'file-changes.json'));
builtinCommands.push({ id: resetChoice, title: "File: Reset choice for 'File operation needs preview'" });
const labels = createResourceLabels({ extensions: init.extensions.allExtensions, storage, log });
const docs = createDocuments({ fileChoice, trusted: async () => gate.restricted || await trust.current(), comments: syntax, lookup, languageStatus, applyNotebookEdits: edits => notebooks.applyEdits(edits),
  labels,
  cellDocument: uri => notebooks.cellDocument(uri), shownCells: id => notebooks.shownCells(id), openCell: (uri, options) => notebooks.openCell(uri, options), saveNotebook: uri => saves.$save(uri),
  setCellLanguage: (uri, languageId) => notebooks.setCellLanguage(uri, languageId), extensions: init.extensions.allExtensions,
  closeTab: id => tabs.service.$closeTab([id], false),
  saveAsPrompt: target => ui.saveAsPrompt(target), seenFolders: () => seenWorkspace()?.folders ?? [],
  confirm: (...args) => ui.modalMessage(...args),
  setFormatters: values => menus.setFormatters(values),
  openList: (...args) => ui.open(...args),
  updateSetting: settings.service.$updateConfigurationOption,
  encodingOf: (...args) => encodings.read(...args), schemaText: name => schemas.text(name),
  openLink: (uri, beside, token) => uri.scheme === 'mailto' ? ui.openExternal(uri, encodeURI(uri.toString(true)), true)
    : openers.open(uri, undefined, { allowContributedOpeners: true, openToSide: beside, clicked: true }, token),
  snippetPlaces: () => ({ workspace: openWorkspace, label: uri => labels.format(uri)?.resourceLabel }),
  workspace: init.workspace, ext, request, send, languages, activate, report, execute, snippetFiles, configuration });
// Folders that extensions provide are only for extensions and what follows them. So are those of another computer, but programs start there, too.
const openWorkspace = mode.folders ? providedWorkspace(init.workspace, mode.folders) : workspaceThere(mode, init.workspace.id) ?? wholeWorkspace(init.workspace);
const isElsewhere = mode.folders !== undefined || mode.remote !== undefined;
const programWorkspace = isElsewhere ? openWorkspace : init.workspace;
const folderNames = createFolderNames({ workspace: openWorkspace, labels, send });
const seenWorkspace = () => sharedWorkspace(openWorkspace, labels.suffix);
const mounts = createMounts({ files: docs.files, send, reached: () => dispatch(followProvided()) });
const encodings = workspaceEncodings({ init, folders: openWorkspace.folders, docs, configuration });
const ui = createUI({ ext, request, send, flushOutput, log, logLevel: init.logLevel, workspace: init.workspace, execute, dispatch, activate,
  provided: id => trees.provided(id), extensions: init.extensions.allExtensions, isApart: id => !!hosts.place(id),
  files: () => docs.services.MainThreadFileSystem, outputFile: (...args) => notebooks.outputFile(...args), storage });
const browserNetwork = createBrowserNetwork({ ext, ui, trusted: () => trust.current() });
const forwarding = { browserNetwork, ext, request, send, log, ui, configuration,
  preview: url => browsers.open({ url }), visit: (url, clicked) => ui.openExternal(URI.parse(url), url, clicked),
  saveSetting: (key, value) => settings.service.$updateConfigurationOption(ConfigurationTarget.USER, key, value),
  extensions: starters, newSource: parent => new CancellationTokenSource(parent) };
const isThere = mode.remote !== undefined && mode.granted;
const tunnels = isThere ? createPortsThere({ ...forwarding, authority: mode.remote, workspace: openWorkspace, place: () => authority.place(), extensions: init.extensions.allExtensions, storage, logger, activate, execute })
  : createTunnels(forwarding);
const pipes = createPipes({ sockets: () => ext.ExtHostManagedSockets, log });
const authority = createAuthority({ authority: mode.remote, ext, labels, pipes, send });
const there = mode.remote !== undefined ? createThere({ authority: mode.remote, place: authority.place, logger, hosts, docs, settings, workspace: openWorkspace, granted: () => mode.granted, git: gitThere, report,
  reached(server) {
    search.there.joined(server);
    if (isThere) dispatch(tunnels.joined(server, authority.ports()));
  } }) : undefined;
const managed = createManagedSockets({ ext, pipes, request, send, ui, extensions: starters,
  trusted: () => trust.current() });
builtinCommands.push(...managed.commands);
const embeddings = createEmbeddings({ ext, extensions: init.extensions.allExtensions, activate, request, send, ui, report });
builtinCommands.push(...embeddings.contributions);
const related = createRelated({ ext, extensions: init.extensions.allExtensions, activate, request, send, ui });
builtinCommands.push(...related.contributions);
const languageModels = createLanguageModels({ ext, activate, extensions: init.extensions.allExtensions, report, ui });
const languageModelTools = createLanguageModelTools({ ext, activate, extensions: init.extensions.allExtensions, ui, report });
const fileDecorations = createFileDecorations({ ext, send, report });
const tabs = createTabs({ ext, request });
// The file of the active editor of any kind, for variables, tasks and terminals.
const activeFile = () => tabs.front() ? tabs.activeFile() : isElsewhere ? docs.activeDocument()?.path : docs.activeFile();
const browsers = createBrowserTabs({ ext, request, send });
lendTabs(init.extensions.allExtensions, browsers.debugger);
const diff = createDiff({ docs, request, configuration, editors: customEditors });
const multiDiff = createMultiDiff({ diff, docs, send, request });

const custom = createCustomEditors({
  ext, activate, request, send, docs, panels: ui.panels, contributions: customEditors, folders: openWorkspace.folders,
  storage: URI.joinPath(init.environment.workspaceStorageHome, init.workspace.id).fsPath,
  notebooks: { typesOf: path => notebooks.typesOf(path), typeOf: path => notebooks.typeOf(path), open: (...args) => notebooks.openFile(...args) },
  settings: () => configuration.defaults.merge(configuration.userLocal, configuration.workspace), files: () => docs.services.MainThreadFileSystem,
  enabled: when => menus.taskEnabled(when), configuration: () => configuration, tabs,
});
let toldTypes;
function tellEditorTypes() {
  const types = editorTypes(custom.offered(), notebooks.types);
  // Files that open early wait for the last editors.
  const more = menus.isWaiting(customEditors.map(({ when }) => when)) || undefined;
  if (toldTypes === (toldTypes = JSON.stringify([types, more]))) return;
  send({ type: 'editorTypes', types, more });
}
const notebooks = createNotebooks({
  features: docs.forCells,
  execute, saveAsPrompt: ui.saveAsPrompt,
  menusChanged: () => menus.changed(), putCell: docs.putCell, syncCells: docs.syncCells,
  variableMenu: values => menus.place('notebook/variables/context', values), sourceMenu: () => menus.choices('notebook/kernelSource'), isDebugging: () => debug.isActive(),
  problems: ui.services.MainThreadDiagnostics,
  ext, activate, send, request, report, dispatch, extensions: gate.isOpen('MainThreadNotebook') ? init.extensions.allExtensions : [], far, configuration,
  saveSetting: (...args) => settings.service.$updateConfigurationOption(...args), files: () => docs.files,
  closeTab: id => tabs.service.$closeTab([id], true),
  kernelFile: join(URI.joinPath(init.environment.workspaceStorageHome, init.workspace.id).fsPath, 'notebook-kernels.json'),
  setContext: (key, value) => menus.setContext(key, value),
  storage: URI.joinPath(init.environment.workspaceStorageHome, init.workspace.id).fsPath,
});

const accounts = createAccounts({ ext, activate, request, ui, send, execute, extensions: init.extensions.allExtensions,
  store: createAccountStore(join(dataDir, 'state', 'global', 'accounts.json'), join(dataDir, 'state', init.workspace.id, 'accounts.json')) });
builtinCommands.push(...accounts.contributions);
followStorage((id, text) => void ext.ExtHostStorage.$acceptValue(true, id, text));
const profiles = createProfiles({ ext, activate, extensions: init.extensions.allExtensions, ui, request, send, settings, profileStorage });
builtinCommands.push(...profiles.contributions);
if (canShare(init.extensions.allExtensions)) {
  builtinCommands.push({ id: shareCommand, title: say('Share...') });
}
const identity = createWorkspaceIdentity({
  ext, extensions: init.extensions.allExtensions, workspace: init.workspace, activeFile,
  activate, trusted: uri => trust.service.$isResourceTrusted(uri), request, send, ui,
});
builtinCommands.push(...identity.commands);
const semantic = createSemanticSearch({
  ext, extensions: init.extensions.allExtensions, workspace: init.workspace, configuration, docs,
  activate, trusted: uri => trust.service.$isResourceTrusted(uri), request, send, ui,
});
builtinCommands.push(...semantic.commands);
const speech = createSpeech({
  ext, extensions: init.extensions.allExtensions, activate, docs, configuration, language: init.environment.appLanguage,
  setContext: (key, value) => menus.setContext(key, value), request, send, ui,
});
builtinCommands.push(...speech.commands);
const mcp = createMcp({
  ext, extensions: starters, workspace: init.workspace, configuration, activate,
  request, send, ui, accounts, enabled: when => menus.taskEnabled(when), trusted: () => trust.current(),
});
builtinCommands.push(...mcp.commands);
builtinCommands.push(...testingProfileCommands);
const contributedCommands = builtinCommands.concat(info.flatMap(extension => extension.commands));
const walkthroughs = createWalkthroughs({
  entries: guides, enabled: when => menus.taskEnabled(when), folders: init.workspace?.folders ?? [], send, activate,
  exists: (...args) => search.methods.$checkExists(...args),
});
const titleVariables = createTitleVariables(send);
const remotes = createRemoteExplorer({ views, storage, log, changed: () => menus.refresh() });
const menus = createMenus({
  activeNotebook: notebooks.activeContext, activePanel() {
    const panel = ui.panels.activeEditor(), tab = tabs.front();
    // Pictures, sounds, videos and PDFs have no page of an extension, but are editors of the same kind.
    if (!panel && tab?.kind === 'custom' && tab.path) return { id: tab.id, viewType: tab.viewType, path: tab.path };
    return panel?.path ? { ...panel, languageId: docs.editorDocument(panel.path)?.languageId } : panel;
  },
  contributedCommands, init, workspace: openWorkspace, mode, configuration, send, activeDocument: docs.activeDocument, activeTab: tabs.front, activeDiff: diff.active, views, containers, remotes, welcome, viewActions,
  scmChanged: () => scm.refreshMenus(), treeChanged: () => trees.refreshMenus(),
  timelineChanged: () => timeline.refreshMenus(),
  toolsChanged(context, policy) {
    titleVariables.refresh(context);
    languageModelTools.refresh(context, policy);
  },
  commentsChanged: () => reviews.refresh(), guidesChanged: () => walkthroughs.refresh(),
  placesChanged() {
    rowPlaces.refresh();
    if (customEditors.some(({ when }) => when)) tellEditorTypes();
  },
});
const rowPlaces = createPlaceMenus({ menus, send, execute: (...args) => execute(...args) });
gitRows(rowPlaces);
graphRows(rowPlaces);
plainRows(rowPlaces);
tunnels.useRows(find => portRows(rowPlaces, find));
extensionRows(rowPlaces, init.extensions.allExtensions);
const schemas = createSchemas({
  ...schemaSources, menuKeys: menus.contextKeys, commandIds: () => services.MainThreadCommands.$getCommands(),
  async parts(keys) {
    const { ok, value } = await request({ type: 'schemaParts', keys });
    return ok ? value : { settings: [], themes: [], commands: {}, keys: [] };
  },
});
const debugScript = createScriptDebugger({ ask: ui.services.MainThreadMessageService.$showMessage, execute });
const share = createShare({ ext, menus, request, send, ui, docs, notebooks, diff, custom, workspace: init.workspace, configuration });
const power = createPower({
  ext, send, request, enabled: process.env.CODE_GPUI_NATIVE_POWER === '1'
    && init.extensions.allExtensions.some(e => e.enabledApiProposals?.includes('environmentPower')),
});
const metered = createMetered({ ext });
const openers = createUriOpeners({ ext, activate, request, configuration, ui, docs, browsers, execute, log, tunnel: tunnels.resolve });
const typedUrl = createOpenUrl({ ui, send, file: join(dataDir, 'state', init.workspace.id, 'last-url.json'), open(uri, original) {
  if (uri.scheme === 'mailto') return ui.openExternal(uri, original, true);
  if (!['http', 'https'].includes(uri.scheme)) return execute('vscode.open', [uri]);
  return openers.open(uri, original, { allowContributedOpeners: true });
} });
builtinCommands.push(...typedUrl.contributions);
const editorInsets = createEditorInsets({ docs, ext, request, send, workspace: init.workspace, extensions: init.extensions.allExtensions });
const reviews = createReviewComments({ ext, docs, menus, places: rowPlaces, send, activate, log });
const pageMenus = createPageMenus({ panels: ui.panels, menus, send, dispatch, execute });
const timeline = createTimeline({ ext, send, activate, execute, read: diff.read, dispatch, log, menus });
/** A line moves at the top of a view until this ends. */
function viewProgress(location) {
  const id = localProgressId(), progress = ui.services.MainThreadProgress;
  progress.$startProgress(id, { title: say('Loading...'), location });
  return () => progress.$progressEnd(id);
}
const trees = createTrees({ ext, views, send, execute, dispatch, menus, activate, log, progress: viewProgress,
  places: { folders: () => seenWorkspace()?.folders ?? [], service: () => docs.files } });
const tips = richTips({ send, sources: { ...ui.tips, tree: trees.tip, place: folderNames.tip } });
const terminals = createTerminals({
  menus, configuration, taskTerminals: process.env.CODE_GPUI_TASK_TERMINALS === '1', execute, log,
  ext, send, dispatch, activeFile,
  // No terminal can be in the folder of an extension.
  workspace: mode.folders ? init.workspace : programWorkspace,
  report, activate, request, extensions: gate.isOpen('MainThreadTerminalService') ? init.extensions.allExtensions : [], storage,
  far: mode.remote !== undefined ? { authority: mode.remote, workspace: openWorkspace, files: () => docs.files, home: () => there.home() } : undefined,
});
terminalRows(rowPlaces, terminals.number);
const inputs = createInputResolver({ request, execute, send,
  answers: lastAnswers(join(URI.joinPath(init.environment.workspaceStorageHome, init.workspace.id).fsPath, 'inputs.json')) });
const terminalShell = usualShell(mode.remote !== undefined);
const tasks = createTasks({ ext, menus, activate, resolveInputs: inputs.resolve, workspace: programWorkspace, terminals,
  extensions: gate.isOpen('MainThreadTask') ? init.extensions.allExtensions : [],
  authority: mode.remote, isProvided: mode.folders !== undefined, files: () => docs.files, usualShell: terminalShell.wait,
  diagnostics: ui.problems, isOpen: docs.has,
  activeFile, userFile: userTasks(dataDir), send, request, report, dispatch, ui,
  setting: key => configuration.defaults.merge(configuration.userLocal, configuration.workspace).getValue(key),
  ownSetting: key => configuration.userLocal.getValue(key),
  openFile: (path, options) => docs.showTextDocument(typeof path === 'string' ? URI.file(path) : path, options),
  showProblems: () => execute('workbench.actions.view.problems'), execute,
  recent: recentTasks(join(URI.joinPath(init.environment.workspaceStorageHome, init.workspace.id).fsPath, 'recent-tasks.json')),
  isDirty: tabs.isAnyDirty, saveAll: () => saves.$saveAll(false), isUnsaved: path => docs.isDirty(path), textOf: path => docs.text(path),
  saveSetting: (key, value) => settings.service.$updateConfigurationOption(
    configuration.workspace.getValue(key) === undefined ? ConfigurationTarget.USER : ConfigurationTarget.WORKSPACE, key, value) });

const watchEditors = init.extensions.allExtensions.some(e => e.enabledApiProposals?.includes('textEditorDiffInformation'));
const scm = createScm({ ext, activate, execute, send, dispatch, menus, places: rowPlaces, docs, diff, multiDiff, request, watchEditors });
const testing = createTesting({ ext, activate, send, dispatch, request, menus, places: rowPlaces, storage, execute, choose: ui.choose, openTexts: docs.openTexts, files: () => docs.files,
  showPlaces: (args, related) => showLocations(GO, args, request, docs.opens, docs.placeTexts, related),
  setting: key => configuration.defaults.merge(configuration.userLocal, configuration.workspace).getValue(key), saveAll: () => saves.$saveAll(false) });
askWindow(async pid => {
  const { ok, value } = await request({ type: 'shellBusy', pid });
  return !ok || value !== false;
});
const debug = createDebug({
  ext, extensions: gate.isOpen('MainThreadDebugService') ? init.extensions.allExtensions : [], configuration, docs, request, send, report, workspace: programWorkspace,
  computer: tasks.computer, activeFile, activate, dispatch, menus, places: rowPlaces,
  resolveInputs: inputs.resolve, resolveVariables: tasks.resolveVariables, runDebugTask: tasks.runDebugTask, execute,
  testRuns: testing.debugged, ask: (...dialog) => ui.modalMessage(...dialog),
  progress: { service: ui.services.MainThreadProgress, nextId: localProgressId },
  openLink: url => openWelcomeLink(url, execute, (uri, text) => openers.open(uri, text, { allowContributedOpeners: true })),
  saveAll: () => saves.$saveAll(false),
  async saveDraft() {
    const tab = tabs.active(), doc = docs.activeDocument();
    if (!tab?.isDirty || tab.input.uri?.scheme !== 'untitled') return;
    if (doc?.draft) await docs.virtual.saveDraft(doc);
    else await ui.saveAsPrompt({ kind: 'activeDraft' });
  },
});
const themes = createThemes({ extensions: init.extensions.allExtensions, ext, settings, send, semanticTokens: docs.semanticTokens,
  open: async (content, language) => docs.virtual.show(await docs.virtual.createDraft({ content, language }), { pinned: true }) });
// API commands live inside Code OSS and are not announced through
// $registerCommand. Expose aliases only for handlers this host implements.
const providerCommands = new Set([...docs.api.keys(), '_resolveNotebookContentProvider']);
ExtHostApiCommands.register({
  registerApiCommand({ id, internalId }) {
    if (providerCommands.has(internalId) || testing.commands.has(internalId)) providerCommands.add(id);
  },
  registerCommand() {},
});
const commands = new Set();
const awaited = new Set();
let started;
/** A command can still come from an extension that starts together with the window. VS Code waits at most 30 seconds for those. */
async function commandComes(id) {
  if (commands.has(id)) return;
  started ??= Promise.race([activate('*').catch(() => {}), delay(30000, undefined, { ref: false })]);
  const { promise, resolve } = Promise.withResolvers();
  const look = other => { if (other === id) resolve(); };
  awaited.add(look);
  try { await Promise.race([started, promise]); } finally { awaited.delete(look); }
}
const declared = contributedCommands.map(command => command.id);
const editor = createEditorCommands({ active: docs.enteredText, request });
const typing = createTyping({
  extensions: init.extensions.allExtensions, commands, activate, execute: (id, args) => execute(id, [args]),
  contributed: (id, args) => ext.ExtHostCommands.$executeContributedCommand(id, args), send,
});
const indentationCommands = new Set(['indentUsingTabs', 'indentUsingSpaces', 'changeTabDisplaySize',
  'detectIndentation', 'indentationToTabs', 'indentationToSpaces', 'indentLines', 'outdentLines'].map(id => 'editor.action.' + id));
const cursorCommands = new Set([
  'editor.action.addSelectionToNextFindMatch', 'editor.action.addSelectionToPreviousFindMatch',
  'editor.action.selectHighlights', 'editor.action.insertCursorAtEndOfEachLineSelected',
  'editor.action.insertCursorAbove', 'editor.action.insertCursorBelow', 'removeSecondaryCursors',
  'editor.action.moveSelectionToNextFindMatch', 'editor.action.moveSelectionToPreviousFindMatch',
  'editor.action.changeAll', 'editor.action.addCursorsToBottom', 'editor.action.addCursorsToTop',
  'editor.action.focusNextCursor', 'editor.action.focusPreviousCursor',
]);
const lineCommands = new Set([
  'editor.action.jumpToBracket',
  'editor.action.selectToBracket',
  'editor.action.removeBrackets',
  'editor.action.commentLine',
  'editor.action.addCommentLine',
  'editor.action.removeCommentLine',
  'editor.action.blockComment',
  'editor.action.moveLinesUpAction',
  'editor.action.moveLinesDownAction',
  'editor.action.copyLinesUpAction',
  'editor.action.copyLinesDownAction',
  'editor.action.duplicateSelection',
  'editor.action.deleteLines',
  'editor.action.insertLineBefore',
  'editor.action.insertLineAfter',
  'editor.action.joinLines',
  'editor.action.sortLinesAscending',
  'editor.action.sortLinesDescending',
  'editor.action.reverseLines',
  'editor.action.removeDuplicateLines',
  'editor.action.trimTrailingWhitespace',
  'editor.action.transpose',
  'deleteAllLeft',
  'deleteAllRight',
  'editor.action.transformToUppercase',
  'editor.action.transformToLowercase',
  'editor.action.transformToTitlecase',
  'editor.action.transformToCamelcase',
  'editor.action.transformToPascalcase',
  'editor.action.transformToSnakecase',
  'editor.action.transformToKebabcase',
]);
const editorPickers = new Set([
  'workbench.action.showAllEditors', 'workbench.action.showAllEditorsByMostRecentlyUsed',
  'workbench.action.showEditorsInActiveGroup', 'workbench.action.quickOpenPreviousRecentlyUsedEditor',
  'workbench.action.quickOpenLeastRecentlyUsedEditor', 'workbench.action.quickOpenPreviousRecentlyUsedEditorInGroup',
  'workbench.action.quickOpenLeastRecentlyUsedEditorInGroup',
]);
const editorZoom = new Set(['editor.action.fontZoomIn', 'editor.action.fontZoomOut', 'editor.action.fontZoomReset']);
const setLayoutCommands = new Set(['vscode.setEditorLayout', 'layoutEditorGroups']);
const moveCopyCommands = new Set(['moveActiveEditor', 'copyActiveEditor']);
const wordSegments = createWordSegments();
const getLayout = 'vscode.getEditorLayout';
const searchResults = 'search.action.getSearchResults';
const layoutCommands = new Set([
  'workbench.action.toggleCenteredLayout', 'workbench.action.toggleZenMode', 'workbench.action.exitZenMode',
  'workbench.action.zenHideEditorTabs', 'workbench.action.zenShowEditorTab', 'workbench.action.zenShowMultipleEditorTabs',
  'workbench.action.toggleMaximizeEditorGroup', 'workbench.action.maximizeEditorHideSidebar',
  'workbench.action.minimizeOtherEditors', 'workbench.action.minimizeOtherEditorsHideSidebar',
  'workbench.action.toggleEditorWidths', 'workbench.action.evenEditorWidths',
  'workbench.action.increaseViewSize', 'workbench.action.decreaseViewSize',
  ...['Top', 'Left', 'Right', 'Bottom'].map(side => 'workbench.action.positionPanel' + side),
  'workbench.action.increaseViewWidth', 'workbench.action.decreaseViewWidth',
  'workbench.action.increaseViewHeight', 'workbench.action.decreaseViewHeight',
  'workbench.action.focusNextGroup', 'workbench.action.focusPreviousGroup',
  ...['First', 'Second', 'Third', 'Fourth', 'Fifth', 'Sixth', 'Seventh', 'Eighth', 'Last']
    .map(position => 'workbench.action.focus' + position + 'EditorGroup'),
  ...['Left', 'Right', 'Above', 'Below'].flatMap(direction => [
    'workbench.action.focus' + direction + 'Group', 'workbench.action.focus' + direction + 'GroupWithoutWrap',
  ]),
  ...['Left', 'Right', 'Up', 'Down'].flatMap(direction => [
    'workbench.action.moveActiveEditorGroup' + direction, 'workbench.action.duplicateActiveEditorGroup' + direction,
  ]),
  ...['', 'Left', 'Right', 'Up', 'Down', 'Orthogonal'].map(direction => 'workbench.action.splitEditor' + direction),
  ...['Left', 'Right', 'Above', 'Below'].map(direction => 'workbench.action.newGroup' + direction),
  ...['Left', 'Right', 'Above', 'Below', 'Previous', 'Next', 'First', 'Last']
    .map(target => 'workbench.action.moveEditorTo' + target + 'Group'),
  'workbench.action.moveEditorLeftInGroup', 'workbench.action.moveEditorRightInGroup',
  'workbench.action.moveEditorToStart', 'workbench.action.moveEditorToEnd', ...moveCopyCommands,
  getLayout, ...setLayoutCommands,
  ...['Single', 'TwoColumns', 'ThreeColumns', 'TwoRows', 'ThreeRows', 'TwoByTwoGrid', 'TwoColumnsBottom', 'TwoRowsRight']
    .map(name => 'workbench.action.editorLayout' + name),
]);
const editorViewCommands = new Set(['toggleMinimap', 'toggleStickyScroll', 'focusStickyScroll', 'selectNextStickyScrollLine',
  'selectPreviousStickyScrollLine', 'goToFocusedStickyScrollLine', 'selectEditor', 'toggleColumnSelection']
  .map(name => 'editor.action.' + name).concat('workbench.action.toggleMultiCursorModifier'));
const whitespaceCommands = new Set([
  'editor.action.toggleRenderWhitespace',
  ...['none', 'boundary', 'selection', 'trailing', 'all'].map(mode => 'editor.action.renderWhitespace.' + mode),
]);

const terminalFind = new Set(['focusFind', 'findNext', 'findPrevious', 'hideFind',
  'toggleFindCaseSensitive', 'toggleFindWholeWord', 'toggleFindRegex'].map(op => 'workbench.action.terminal.' + op));

const shellCommands = new Map([
  ['workbench.action.terminal.showQuickFixes', () => terminals.quickFixes()],
  ['workbench.action.terminal.newWithProfile', options => terminals.startProfile(options)],
]);

const inlineActions = new Map(['trigger', 'showNext', 'showPrevious', 'commit', 'hide', 'acceptNextWord', 'acceptNextLine', 'jump', 'commitAlternativeAction']
  .map(action => ['editor.action.inlineSuggest.' + action, action]));

function moveCopyEditorArguments(id, options) {
  // Omitting the argument uses the native defaults. An explicit options
  // object requires a target, as in the shared move/copy command metadata.
  if (options === undefined) return {};
  const { to, by, value } = options ?? {};
  if (!['first', 'last', 'left', 'right', 'up', 'down', 'center', 'position', 'previous', 'next'].includes(to)
    || (by !== undefined && by !== 'tab' && by !== 'group')
    || (value !== undefined && (!Number.isInteger(value) || value < -2147483648 || value > 2147483647))) {
    throw new Error(`Invalid ${id} arguments.`);
  }
  return { to, by, value };
}

// Only forward the fields in Code - OSS EditorGroupLayout. Child splits
// alternate axes, and size can be a fraction or a measured grid dimension.
function editorLayout(layout) {
  let leaves = 0;
  function visit(node, depth) {
    if (!node || typeof node !== 'object' || Array.isArray(node)) throw new Error('Invalid editor layout group.');
    const group = {};
    if (node.orientation !== undefined) {
      if (depth || (node.orientation !== 0 && node.orientation !== 1)) throw new Error('Invalid editor layout orientation.');
      group.orientation = node.orientation;
    }
    if (depth && node.size !== undefined) {
      if (!Number.isFinite(node.size) || node.size < 0) throw new Error('Invalid editor layout group size.');
      group.size = node.size;
    }
    if (!depth || node.groups !== undefined) {
      if (!Array.isArray(node.groups) || !node.groups.length) throw new Error('Invalid editor layout group list.');
      if (depth >= 16 || node.groups.length > 64) throw new Error('Editor layout exceeds the group or depth limit.');
      group.groups = node.groups.map(child => visit(child, depth + 1));
    } else if (++leaves > 64) {
      throw new Error('Editor layout exceeds 64 groups.');
    }
    return group;
  }
  return visit(layout, 0);
}

async function openView(view) {
  // A provider may itself request focus from inside its activation callback.
  if (!ui.panels.registered(view.viewId)) await activate('onView:' + view.viewId);
  // Activation may change context keys. Don't resurrect a hidden provider.
  if (menus.findView(view.viewId + '.focus') !== view) throw new Error('View changed: ' + view.viewId);
  return view.tree ? trees.show(view.viewId) : ui.showView(view);
}

// Native moves and session recovery must never fall through to an arbitrary
// extension command if its view was removed or replaced by another provider.
async function showContributedView({ viewId, extensionId, tree }) {
  try {
    const view = menus.findView(viewId + '.focus');
    if (!view || view.viewId !== viewId || view.extensionId !== extensionId || view.tree !== tree) {
      throw new Error('View changed: ' + viewId);
    }
    await activate('onView:' + viewId);
    if (!(tree ? trees.has(viewId) : ui.panels.registered(viewId))) {
      // The extension may register one later.
      trees.missed(viewId);
      log('No provider is registered for the view ' + viewId);
      return void send({ type: 'viewOpenFailed', viewId });
    }
    await openView(view);
  } catch (error) {
    send({ type: 'viewOpenFailed', viewId });
    throw error;
  }
}

/** Which closed part of Restricted Mode a command belongs to. */
function closedPart(id, args) {
  if (tunnels.commands.has(id)) return 'ports';
  if (tasks.commands.has(id)) return 'tasks';
  if (debug.commands.has(id)) return 'debug';
  if (testing.commands.has(id)) return 'tests';
  if (notebooks.commands.has(id) || notebooks.takesPlace(id, args[0])) return 'notebooks';
  if (terminalFind.has(id) || shellCommands.has(id)) return 'terminals';
}

async function execute(id, args = [], current) {
  walkthroughs.ran(id);
  const part = gate.restricted && closedPart(id, args);
  if (part && gate.closes(part)) return gate.refuse(part);
  if (id === checkManaged) return;
  // Only explicit native requests can begin or control microphone sessions.
  if (speech.handles(id) || mcp.handles(id)) return;
  if (id === RUN) return runCommands(args[0], { execute, message: (level, text) => send({ type: 'message', level, text }) });
  if (profiles.commands.has(id)) return profiles.commands.get(id)();
  if (id === semanticCommand && semantic.commands.length) return semantic.run();
  if (id === compareEmbeddings && embeddings.contributions.length) return embeddings.compare();
  if (id === openUrl) return typedUrl.run();
  if (id === resetChoice) return fileChoice.keep(false);
  if (id === searchRelated && related.contributions.length) return related.search();
  if (notebooks.commands.has(id)) return notebooks.commands.get(id)(...args);
  if (notebooks.takesPlace(id, args[0])) return notebooks.runAt(id, ...args);
  if (reviews.commands.has(id)) return reviews.commands.get(id)(args[0]);
  if (accounts.commands.has(id)) return accounts.commands.get(id)(...args);
  if (outputCommands.has(id)) return send({ type: 'outputChannel', op: outputCommands.get(id) });
  if (id === 'workbench.action.editor.nextChange' || id === 'workbench.action.editor.previousChange') {
    return send({ type: 'navigateScmChange', previous: id.endsWith('.previousChange') });
  }
  if (id === 'scm.openChanges') return scm.action({ op: 'compare' });
  if (testing.commands.has(id)) return testing.action({ op: testing.commands.get(id), args });
  if (inlineActions.has(id)) return send({ type: 'inlineAction', action: inlineActions.get(id) });
  if (locationCommands.has(id)) {
    // The view with references shows them itself when the setting says so.
    await activate('onCommand:' + id);
    if (!commands.has(id)) return showLocations(id, args, request, docs.opens, docs.placeTexts);
  }
  if (identity.commands.some(command => command.id === id)) return identity.run(id);
  if (id === shareCommand) return share.share(false);
  if (docs.snippetCommands.has(id)) return docs.snippetCommands.get(id)(args[0]);
  if (id === 'editor.action.pasteAs' || id === 'editor.action.pasteAsText') {
    const plain = id === 'editor.action.pasteAsText';
    return docs.paste(() => ui.readForPaste(plain), plain, args[0]);
  }
  if (id === 'editor.action.triggerParameterHints') return send({ type: 'triggerSignature' });
  if (id === 'editor.action.wordHighlight.next' || id === 'editor.action.wordHighlight.prev') {
    return send({ type: 'navigateHighlight', previous: id.endsWith('.prev') });
  }
  if (foldingCommands.includes(id)) return send({ type: 'foldingCommand', id, args: foldingArguments(id, args[0]) });
  if (id === 'editor.action.wordHighlight.trigger') return send({ type: 'triggerHighlight' });
  if (id === 'editor.action.openLink') return send({ type: 'openDocumentLink' });
  if (id === 'editor.action.triggerSuggest') return send({ type: 'triggerSuggest', automatic: args[0]?.auto === true });
  if (id === 'editor.action.smartSelect.expand' || id === 'editor.action.smartSelect.grow') {
    return send({ type: 'smartSelect', shrink: false });
  }
  if (id === 'editor.action.smartSelect.shrink') return send({ type: 'smartSelect', shrink: true });
  if (id === 'workbench.action.editor.changeEncoding') {
    const doc = docs.activeDocument();
    if (doc?.path) await request({ type: 'changeEncoding', path: doc.path, version: doc.version });
    return;
  }
  if (id === 'workbench.action.editor.changeEOL') {
    const doc = docs.activeDocument();
    if (doc?.path || doc?.writable) await request({
      type: 'changeEol', path: doc.path, uri: doc.uri?.toString(), model: doc.model, version: doc.version,
    });
    return;
  }
  if (indentationCommands.has(id)) {
    return editor.run(doc => doc?.path && { type: 'indentation', command: id, path: doc.path, version: doc.version });
  }
  if (movementCommands.has(id)) return moveCursor(id, args[0], editor);
  if (cursorCommands.has(id)) {
    return editor.run(doc => doc && { type: 'multiCursor', command: id, ...editorTarget(doc), tabId: undefined });
  }
  if (id === 'tab' || lineCommands.has(id)) {
    return editor.run(doc => doc && {
      type: 'editorCommand', command: id, ...editorTarget(doc),
      excludeBrackets: id === 'editor.action.selectToBracket' && args[0]?.selectBrackets === false || undefined,
      autoSave: id === 'editor.action.trimTrailingWhitespace' && args[0]?.reason === 'auto-save',
    });
  }
  if (editorCommands.has(id) && !typing.owns(id)) return editor.command(id, args[0]);
  if (id === 'workbench.action.files.saveAll') return void await saves.$saveAll(true);
  if (id === 'workbench.action.quickOpen') {
    return send({ type: 'quickOpen', query: typeof args[0] === 'string' ? args[0] : '' });
  }
  if (editorPickers.has(id)) return send({ type: 'editorPicker', id });
  if (editorZoom.has(id)) return send({ type: 'editorZoom', id });
  if (editorViewCommands.has(id)) {
    const { ok, value } = await request({ type: 'editorViewCommand', id });
    if (!ok) throw new Error(typeof value === 'string' ? value : 'Editor command unavailable.');
    return;
  }
  if (whitespaceCommands.has(id)) {
    const { ok, value } = await request({ type: 'renderWhitespace', id });
    if (!ok) throw new Error(typeof value === 'string' && value ? value : 'Could not update editor.renderWhitespace.');
    return;
  }
  if (id === 'workbench.action.reopenClosedEditor') return send({ type: 'reopenClosedEditor' });
  if (tunnels.commands.has(id)) return tunnels.commands.get(id)(args[0], true);
  if (debug.commands.has(id)) return debug.commands.get(id)(...args);
  if (timelineCommands.has(id)) {
    const path = id === 'files.openTimeline' && args[0]?.scheme === 'file' ? filePath(args[0]) : undefined;
    return send({ type: 'timelineCommand', id, path });
  }
  if (id === 'workbench.action.showAllSymbols') return send({ type: 'showAllSymbols' });
  if (id === 'workbench.action.gotoSymbol') return send({ type: 'gotoSymbol' });
  if (id === 'workbench.action.selectProductIconTheme') return send({ type: 'selectProductIconTheme' });
  if (id === 'workbench.action.selectTheme') return send({ type: 'selectTheme' });
  if (id === 'workbench.action.previewColorTheme') return themes.show(...args);
  if (id === 'workbench.action.closeAuxiliaryBar') return send({ type: 'secondaryBar', visible: false });
  if (id === 'workbench.action.toggleAuxiliaryBar') return send({ type: 'secondaryBar' });
  if (layoutCommands.has(id)) {
    const command = { type: 'layoutCommand', id };
    if (setLayoutCommands.has(id)) command.layout = editorLayout(args?.[0]);
    if (moveCopyCommands.has(id)) command.args = moveCopyEditorArguments(id, args?.[0]);
    const { ok, value } = await request(command);
    if (!ok) {
      const fallback = id === getLayout ? 'Could not read the editor layout.' : 'Could not change the workbench layout.';
      throw new Error(typeof value === 'string' && value ? value : fallback);
    }
    return id === getLayout ? value : undefined;
  }
  if (extensionRequests.has(id)) return extensionRequests.get(id)(...args);
  if (id === '_workbench.configurationSchemas') return schemas.all();
  if (id === 'getContextKeyInfo') return schemas.contextKeys();
  if (id === searchResults) return (await request({ type: 'searchResults' })).value ?? undefined;
  // ExtHostQuickOpen sends a single [options] tuple as the command argument.
  if (id === '_workbench.pickWorkspaceFolder') return pickWorkspaceFolder(openWorkspace, request, args[0]?.[0]);
  if (windowCommands.has(id)) return void send({ type: 'window', ...windowCommands.get(id)(...args) });
  if (id === 'vscode.diff' || id === '_workbench.diff') return diff.show(args, current);
  if (multiDiff.commands.has(id)) return multiDiff.commands.get(id)(...args);
  if (scm.lists.commands.has(id)) return scm.lists.commands.get(id)(...args);
  if (id === '_resolveNotebookContentProvider') return notebooks.contentProviders();
  if (docs.api.has(id)) return docs.runApi(id, args);
  if (id === '_markdown.syntaxScopes') return docs.syntaxScopes(...args);
  if (remotePages.has(id)) return remotePages.get(id)(...args);
  if (remotes.run(id)) return;
  remotes.reveal(views.get(id));
  const view = menus.findView(id);
  if (view) return openView(view);
  const operation = menus.findViewCommand(id);
  if (operation?.op === 'open') return openView(operation.view);
  if (operation) return void send({ type: 'viewCommand', viewId: operation.view.viewId, op: operation.op });
  const inside = menus.findContainer(id);
  if (inside) return inside.place ? void send({ type: 'showViews', id: inside.place }) : openView(inside);
  if (id === 'workbench.action.files.save') {
    const editor = custom.focused();
    if (editor?.model && isUntitled(editor.path)) return void await saves.$save(editor.uri, { saveAs: true });
    return editor?.model ? editor.model.run('save') : docs.save(editor?.path, true);
  }
  if (id === 'workbench.action.browser.open' && args[0] && Object.keys(args[0]).length) {
    return browsers.open(args[0]);
  }
  if (id === 'vscode.openWith' || id === '_workbench.openWith') {
    if (args[0]?.scheme !== 'file' && args[1] === 'default') return docs.show(args[0], args[2]);
    if (args[0]?.scheme !== 'file' && await notebooks.fits(args[0], args[1])) return notebooks.openAt(...args);
    return custom.open({ path: keyOf(URI.revive(args[0])), viewType: args[1], options: args[2] });
  }
  if (id === 'reopenActiveEditorWith') {
    const path = custom.focused()?.path ?? activeFile();
    return path && custom.open({ path, viewType: args[0], pick: !args[0] });
  }
  if (id === 'editor.action.formatDocument') return docs.format();
  if (id === 'editor.action.formatSelection') return docs.format(undefined, true);
  if (id === 'editor.action.formatDocument.none') return docs.format(undefined, false, 'offer');
  if (id === 'editor.action.formatDocument.multiple') {
    const formatter = typeof args[0]?.formatter === 'string' && args[0].formatter;
    return docs.format(undefined, false, formatter ? { formatter } : 'choose');
  }
  if (id === 'editor.action.formatSelection.multiple') return docs.format(undefined, true, 'choose');
  if (id === 'formatter/configure/dfl') return docs.formatting.setDefault(args[0]);
  if (id === 'editor.action.formatChanges') return docs.format(undefined, 'modified');
  if (id === 'editor.action.format') return docs.format(undefined, docs.hasSelection());
  if (id === 'vscode.open' || id === '_workbench.open') {
    if (['https', 'http'].includes(args[0]?.scheme)) {
      const column = Array.isArray(args[1]) ? args[1][0] : args[1]?.position;
      return openers.open(args[0], undefined, { allowContributedOpeners: true, openToSide: column === -2 });
    }
    if (args[0]?.scheme && args[0].scheme !== 'file' && (custom.usual(args[0]) ?? 'default') === 'default') {
      if (await notebooks.fits(args[0])) return notebooks.openAt(args[0], undefined, args[1]);
      return docs.show(args[0], args[1], args[2]);
    }
    return custom.open({ path: keyOf(URI.revive(args[0])), options: args[1] ?? placeOf(args[0]) });
  }
  if (id === 'setContext' || id === '_setContext') {
    dataChannels.setContext(...args);
    return menus.setContext(...args);
  }
  if (id === 'registerWindowTitleVariable') return titleVariables.register(...args);
  if (terminalFind.has(id)) return terminals.find(id);
  if (shellCommands.has(id)) return shellCommands.get(id)(args[0]);
  if (tasks.commands.has(id)) return tasks.commands.get(id)(args[0]);
  const takesPlace = id === 'editor.action.linkedEditing' || id === 'editor.action.rename';
  if (takesPlace && args[0]?.[0]?.scheme === 'file' && args[0][1]?.lineNumber) {
    const [resource, { lineNumber, column }] = args[0];
    const selection = { startLineNumber: lineNumber, startColumn: column, endLineNumber: lineNumber, endColumn: column };
    await docs.showTextDocument(URI.revive(resource), { selection });
    args = [];
  }
  if (id === 'vscode.moveViews' && !(Array.isArray(args[0]?.viewIds) && typeof args[0].destinationId === 'string')) {
    throw new Error('Invalid arguments');
  }
  // An extension that registers the same name takes its place.
  if ((nativeCommands.has(id) || resetsContainer(id) || showsChannel(id)) && !commands.has(id)) {
    // A URI computes its file path only when someone asks for it.
    const revive = value => typeof value?.scheme === 'string' && typeof value.path === 'string' ? URI.revive(value) : undefined;
    const plain = value => {
      const uri = revive(value);
      return uri ? { scheme: uri.scheme, path: uri.path, fsPath: uri.fsPath } : value;
    };
    // A path to write to can be a field of the first argument, and so can a change of Git or its repository.
    const field = value => ['outputPath', 'resourceUri', 'rootUri'].find(name => revive(value?.[name]));
    const inside = value => field(value) ? { ...value, [field(value)]: plain(value[field(value)]) } : plain(value);
    const arg = args.length > 1 && id === 'workbench.action.openWalkthrough' ? { walkthrough: args[0], options: args[1] }
      : id.startsWith('git.repositories.') && args.length > 1 ? args.slice(0, 2).map(inside)
      : Array.isArray(args[0]) ? args[0].map(inside) : inside(args[0]);
    // Commands of Git take a repository first, and then a branch or a commit.
    const text = id.startsWith('git.') ? args.slice(1).find(value => typeof value === 'string') : undefined;
    // A command for lists may follow the one that opens a list.
    await ui.listsReady();
    const { ok } = await notebooks.withRuns(() => request({ type: 'nativeCommand', id, arg, text }));
    if (id.startsWith('git.')) await gitApi.follow();
    const uris = [args[0]].flat().map(revive).filter(Boolean);
    if (!ok && resetsContainer(id)) throw new Error('View container is unavailable: ' + id.slice(0, id.lastIndexOf('.')));
    if (!ok && uris.length) throw new Error('Cannot run ' + id + ' for ' + uris.map(uri => uri.toString(true)).join(', '));
    return;
  }
  if (isOwnCommand(id)) throw new Error(`command '${id}' not found`);
  await Promise.all([activate('onCommand:' + id), commandComes(id)]);
  if (current && !current()) return;
  if (needsScriptDebugger(id) && !commands.has(id)) return debugScript();
  try { return await ext.ExtHostCommands.$executeContributedCommand(id, ...args); } catch (error) {
    // Extensions look for this text to see whether a command is there.
    throw error.message === `Contributed command '${id}' does not exist.` ? new Error(`command '${id}' not found`) : error;
  }
}

const saves = workspaceSaves({ docs, notebooks, custom, saveAsPrompt: ui.saveAsPrompt, report });
const search = createSearch({ workspace: init.workspace, configuration, docs, ext, semantic, send, place: { workspace: openWorkspace, readCells: notebooks.readCells,
  provided: mode.remote === undefined ? { files: () => docs.files, wake: scheme => Promise.all([docs.files.activateProvider(scheme), activate('onSearch:' + scheme)]) } : undefined } });
const workspaceReady = Promise.withResolvers();
const trust = await workspaceTrust({ workspace: init.workspace, ext, modalMessage: ui.modalMessage, mode,
  ask: () => send({ type: 'requestTrust' }) });
const network = workspaceNetwork(configuration, async url => {
  const { ok, value } = await request({ type: 'systemProxy', url });
  return ok && typeof value === 'string' ? value : 'DIRECT';
});
const downloads = createDownloads({ ui, trusted: uri => trust.service.$isResourceTrusted(uri) });
const watchers = createWatchers({ folders: init.workspace.folders, ext, log, virtual: docs.virtual, quiet: docs.quiet, configuration });
const folderChanges = createWorkspaceFolders({
  workspace: openWorkspace, disk: isElsewhere ? undefined : init.workspace, seen: seenWorkspace, ready: workspaceReady.promise, request, send, ext, trust,
  refresh() {
    folderNames.tell();
    identity.cancel();
    dispatch(tunnels.reset());
    managed.cancel();
    search.cancelLocal();
    semantic.cancel();
    speech.cancel();
    mcp.cancel();
    debug.cancelReviews();
    tasks.workspaceChanged();
    terminals.refreshEnvironment();
    watchers.rebind();
    gitExtension.rebind();
    return settings.rebind().then(followProvided);
  },
});
// The API runs where Git does.
const gitExtension = createGitExtension({ workspace: init.workspace, extensions: init.extensions.allExtensions,
  ext, trust, request, send, log });
const gitApi = gitThere.own.length ? gitThere : gitExtension;
const services = {
  ...docs.services, ...ui.services,
  MainThreadShare: share.service,
  MainThreadBrowserTunnelProxy: browserNetwork.service,
  MainThreadTunnelService: tunnels.service,
  MainThreadManagedSockets: managed.service,
  MainThreadPower: power.service,
  MainThreadUriOpeners: openers.service,
  MainThreadWindow: { ...ui.services.MainThreadWindow, $openUri: openers.open, $asExternalUri: openers.asExternalUri },
  MainThreadTextEditors: { ...docs.services.MainThreadTextEditors, $getDiffInformation: scm.quick.info.getDiffInformation },
  MainThreadEditorTabs: tabs.service,
  MainThreadBrowsers: browsers.service,
  MainThreadEditorInsets: editorInsets.service,
  MainThreadDownloadService: downloads.service,
  MainThreadDocumentDiff: createDocumentDiff(docs, notebooks),
  MainThreadTimeline: timeline.service,
  MainThreadComments: reviews.service,
  MainThreadDecorations: fileDecorations.service,
  ...accounts.services,
  MainThreadAuthentication: { ...accounts.services.MainThreadAuthentication, ...mcp.authentication },
  MainThreadTreeViews: trees.service,
  MainThreadConfiguration: settings.service,
  MainThreadLocalization: createLocalization(init.extensions.allExtensions, init.environment.appLanguage),
  MainThreadFileSystemEventService: watchers.service,
  MainThreadCustomEditors: custom.service,
  ...notebooks.services,
  MainThreadStorage: storage,
  MainThreadProfileContentHandlers: profiles.service,
  MainThreadGitExtension: gitExtension.service,
  MainThreadCommands: {
    $registerCommand(id) { commands.add(id); typing.registered(id); for (const look of awaited) look(id); },
    $unregisterCommand(id) { commands.delete(id); typing.registered(id); },
    $getCommands: () => [...new Set([...commands, ...declared, ...windowCommands.keys(), '_workbench.downloadResource', 'getContextKeyInfo', 'registerWindowTitleVariable', searchResults, ...multiDiff.commands.keys(), ...scm.lists.commands.keys(), ...outputCommands.keys(), ...inlineActions.keys(),
      ...timelineCommands, ...providerCommands, ...reviews.commands.keys(), ...notebooks.commands.keys(), 'workbench.action.selectProductIconTheme', 'workbench.action.previewColorTheme', '_workbench.pickWorkspaceFolder',
      ...tasks.commands.keys(), ...testing.commands.keys(), 'scm.openChanges', 'workbench.action.editor.nextChange', 'workbench.action.editor.previousChange',
      ...[...views.values()].filter(view => !view.fixed).map(view => 'workbench.view.extension.' + view.container), ...remotes.commands(),
      ...accounts.commands.keys(), openUrl, resetChoice,
      'editor.action.wordHighlight.next', 'editor.action.wordHighlight.prev', 'editor.action.wordHighlight.trigger',
      'editor.action.smartSelect.expand', 'editor.action.smartSelect.grow', 'editor.action.smartSelect.shrink',
      ...shellCommands.keys(), ...terminalFind,
      'editor.action.formatDocument', 'editor.action.formatDocument.multiple', 'editor.action.formatDocument.none',
      'editor.action.formatSelection', 'editor.action.formatSelection.multiple', 'editor.action.formatChanges', 'editor.action.format', 'workbench.action.editor.changeEOL', 'workbench.action.editor.changeEncoding',
      ...indentationCommands, ...cursorCommands, ...movementCommands, ...editorPickers, ...editorZoom, ...whitespaceCommands, ...editorViewCommands,
      ...foldingCommands, ...hierarchyCommands, ...locationCommands,
      'editor.action.openLink',
      'editor.action.pasteAs', 'editor.action.pasteAsText',
      ...lineCommands, ...editorCommands, ...nativeCommands, 'workbench.action.files.saveAll', 'tab', 'workbench.action.quickOpen',
      ...extensionRequests.keys(), ...debug.commands.keys(), ...tunnels.commands.keys(), 'workbench.action.gotoSymbol', 'workbench.action.showAllSymbols', 'workbench.action.reopenClosedEditor',
      'workbench.action.closeAuxiliaryBar', 'workbench.action.toggleAuxiliaryBar', ...layoutCommands, 'editor.action.triggerSuggest',
      ...docs.snippetCommands.keys(), 'editor.action.triggerParameterHints'])],
    $fireCommandActivationEvent: id => activate('onCommand:' + id),
    $executeCommand: (id, args) => execute(id, args?.value ?? args),
  },
  MainThreadWorkspace: withSignIns({
    ...search.methods,
    ...folderChanges.service,
    ...encodings.service,
    ...saves,
    ...trust.service,
    ...identity.service,
    ...network,
  }, request, mode.remote),
  MainThreadExtensionService: runtime.service,
  MainThreadConsole: { $logExtensionHostMessage: event => { log(printed(event.arguments)); } },
  MainThreadErrors: { $onUnexpectedError: runtime.unexpected },
  MainThreadTelemetry: { $publicLog() {}, $publicLog2() {} },
  // Comments for agents, which belong to Chat.
  MainThreadAgentEditorComments: { $createAgentEditorComments() {}, $addComment() {}, $deleteComment() {}, $disposeAgentEditorComments() {} },
  // Registration notifications sent by the host at startup.
  ...embeddings.services,
  ...related.services,
  MainThreadLanguageModels: languageModels.service,
  MainThreadLanguageModelTools: languageModelTools.service,
  MainThreadSCM: scm.service,
  MainThreadQuickDiff: scm.quick.service,
  MainThreadTesting: testing.service,
  MainThreadDebugService: debug.service,
  MainThreadSearch: search.service,
  MainThreadSpeech: speech.service,
  MainThreadMcp: mcp.service,
  MainThreadTask: tasks.service,
  MainThreadTerminalService: terminals.service,
  MainThreadTerminalShellIntegration: terminals.shellService,
};
for (const [name, service] of Object.entries(services)) hosts.set(name, gate.service(name, service));

const firstInit = { ...init, workspace: seenWorkspace(), extensions: { ...init.extensions, allExtensions: original(init.extensions.allExtensions, far) },
  remote: { ...init.remote, authority: mode.remote } };
hosts.start(firstInit, { navigator: nodeNavigator });
let stopped;
silence(process.stdout);
silence(process.stderr);
guardExit(process);
const host = new ExtensionHostMain({
  onMessage: toHost.event, send: packet => queueMicrotask(() => toMain.fire(packet)),
}, { ...firstInit, extensions: { ...firstInit.extensions, myExtensions: places[0].extensions.map(extension => extension.identifier) } }, {
  pid: process.pid,
  async exit(code) {
    await stopped;
    // Give Code - OSS's pending workspace lock write time to finish before
    // its synchronous process-exit hook removes the lock.
    process.exitCode = code;
    setTimeout(() => exit(code), 100).unref();
  },
  fsExists: async path => existsSync(path), fsRealpath: fs.realpath,
}, null);

docs.announceFiles();
await ext.ExtHostConfiguration.$initializeConfiguration(configuration);
// The link service publishes its initial rules when constructed. Wait for
// the extension side to register and configure its receiver first.
const dataChannels = createDataChannels({ activate, configuration, docs, ext,
  extensions: init.extensions.allExtensions, log, storage });
hosts.set('MainThreadDataChannels', gate.service('MainThreadDataChannels', dataChannels.service));
// Extensions may wait for the active editor group during activation, before
// the workbench has opened its first document.
await tabs.initialize();
settings.start(ext.ExtHostConfiguration, () => {
  watchers.rebind();
  associate(configuration, languages);
  dataChannels.refresh();
  notebooks.settingsChanged();
  tunnels.settingsChanged();
  custom.comparisons.settingsChanged();
  if (gate.isOpen('MainThreadDebugService')) debug.settingsChanged();
  terminals.refreshCompletions();
  menus.refresh();
  themes.refresh();
  docs.formatting.refresh();
  docs.documentColors.refresh();
  docs.semanticTokens.refresh();
  docs.folding.refresh();
  docs.codeLenses.refresh();
  docs.inline.refresh();
  docs.inlayHints.refresh();
  docs.documentHighlights.refresh();
  docs.documentLinks.refresh();
}, docs.isDirty);
await themes.initialize();
// One of another computer is known later, and this computer has nothing like it.
const systemShell = mode.remote !== undefined ? '' : process.platform === 'win32' ? process.env.ComSpec || 'cmd.exe' : process.env.SHELL || '/bin/sh';
// The window tells which profile new terminals have, now and after each change.
async function defaultShell({ name = 'Default', path: told, args, env, automation } = {}) {
  const path = told ?? systemShell;
  terminalShell.tell(told ? { path, args, env: env ?? {} } : undefined);
  const profile = { profileName: name, path, args, isDefault: true };
  // The one for tasks also runs the programs of debuggers.
  const own = typeof automation?.path === 'string' && { profileName: name, path: named(automation.path), args: automation.args, isDefault: false };
  await ext.ExtHostTerminalService.$acceptDefaultProfile(profile, own || profile);
}
// Only the other computer knows its variables.
const named = path => mode.remote !== undefined ? path : path.replace(/\$\{env:([^}]+)}/g, (_, name) => process.env[name] ?? '');
await defaultShell();
terminals.start();
await ext.ExtHostLanguages.$acceptLanguageIds([...languages]);
lookup.publish();
// Any text can have colors, even without an extension.
docs.documentColors.refresh();
await ext.ExtHostWorkspace.$initializeWorkspace(seenWorkspace(), 1, mode.trusted || mode.granted);
workspaceReady.resolve();
power.start();
metered.start();
// From now on an error in a callback of one extension, such as a program that
// can't start, doesn't end the others. A closed pipe means that nobody reads.
process.on('uncaughtException', error => { if (error?.code !== 'EPIPE') log(error?.stack || error); });
/** What the window has to know about all extensions. */
const tellExtensions = more => send({ type: 'ready', extensions: info, inactive, builtins, builtinCommands, preferences, settingDefaults, defaultSources, icons, languages: [...languages], modes,
  comments: syntax.snapshot('comments'), brackets: syntax.snapshot('brackets'),
  rules: syntax.snapshot('rules'), locale: hostLanguage(), ...more });
tellExtensions();
send({ type: 'notebookFiles', patterns: notebooks.patterns() });
runtime.announce();
menus.refresh();
tellEditorTypes();
ui.start();
walkthroughs.start().catch(report);
const remotePages = createRemoteHelp({ trees, help: remoteHelp, guides, kinds: remotes.chosen, choose: ui.choose, run: execute,
  open: url => ui.openExternal(URI.parse(url), url) });
if (gate.isOpen('MainThreadDebugService')) debug.refreshLanguages();
themes.publish();
typing.publish();

const pending = new Set();
function dispatch(task) {
  pending.add(task);
  task.catch(report).finally(() => pending.delete(task));
}
if (!gate.restricted) dispatch(gitExtension.start());
if (!inspected) profiler.watch();
// From here on, an error that an extension does not catch counts for the
// extension. It does not end the host for all others.
catchErrors(process, runtime.quiet);

/**
 * New extensions and those that the user turned on run at once, and the others
 * go on. The window hears why, if they have to wait for a restart.
 */
async function addExtensions({ roots, ids }) {
  const { reason, added, list, defaults, ...news } = gate.restricted ? { reason: 'Restricted Mode' } : await addManifests(roots, ids);
  if (reason) return send({ type: 'extensionsRefused', reason });
  for (const part of [runtime, snippetFiles, accounts, languageModelTools, editorInsets, notebooks, tasks, terminals, debug, themes]) part.add(list);
  docs.renewGrammars();
  const commandsOf = added.flatMap(({ info }) => info.commands);
  declared.push(...commandsOf.map(({ id }) => id));
  await syntax.add(list);
  await ext.ExtHostLanguages.$acceptLanguageIds([...languages]);
  await settings.extend(defaults);
  await hosts.add(list);
  tellExtensions({ ...news, late: true });
  send({ type: 'notebookFiles', patterns: notebooks.patterns() });
  menus.add(commandsOf);
  tellEditorTypes();
  typing.add(list);
  lookup.publish();
  walkthroughs.refresh();
  docs.semanticTokens.refresh();
  for (const { description, events } of added) dispatch(waker.wake(description, events));
}

// Activation can change context keys or even switch editors.
function menuCommand(resolve) {
  return event => {
    if (!resolve(event)) return;
    dispatch(activate('onCommand:' + event.command).then(() => {
      const args = resolve(event);
      if (args) return ext.ExtHostCommands.$executeContributedCommand(event.command, ...args);
    }));
  };
}

/** The settings of a folder count as soon as its extension or its computer is there. */
async function followProvided() {
  if (there) await there.follow();
  else if (mode.trusted || mode.granted) {
    const own = farSettings({ files: docs.files, ...ownSettings(openWorkspace) });
    if (own.scopes().length || settings.isFar()) await settings.reach(own);
  }
}

/** The user trusts the folder, but these extensions can't start again yet. */
async function trusted() {
  if (mode.trusted || mode.granted) return;
  if (mode.remote !== undefined || mode.folders) {
    mode.granted = true;
    await followProvided();
  } else {
    mode.trusted = true;
    await settings.rebind();
    await followProvided();
  }
  await ext.ExtHostWorkspace.$onDidGrantWorkspaceTrust();
}

const events = {
  addExtensions(event) {
    dispatch(addExtensions(event).catch(error => send({ type: 'extensionsRefused', reason: error.message })));
  },
  settingsWritten() { dispatch(settings.reread()); },
  resolveAuthority(event) { dispatch(authority.resolve(event)); },
  there(event) {
    if (!there) return;
    if (!event.version || !mode.far) tasks.runsNoneThere();
    dispatch(there.join(event));
  },
  openForwarded({ url }) {
    dispatch(openers.open(URI.parse(url, true), url, { allowContributedOpeners: true, allowTunneling: true, clicked: true }));
  },
  portPrinted({ host, port }) { if (isThere) dispatch(tunnels.printed({ host, port })); },
  provided(event) { dispatch(mounts.ask(event)); },
  browserTabs: browsers.sync, browserTools: browsers.toolsSaid,
  power: power.changed,
  metered: metered.changed,
  policies: settings.setPolicies,
  workspaceChanged: folderChanges.accept,
  trusted,
  editorInset: editorInsets.event,
  ...docs.events, ...ui.events, ...dataChannels.events, ...search.there.events,
  windowState(event) {
    ui.events.windowState(event);
    if (typeof event.reader === 'boolean') notebooks.readerChanged(event.reader);
    if (event.focused === false) docs.focusLost();
  },
  languageStatusAction: languageStatus.click,
  languageStatusWindows: languageStatus.follow,
  accountAction(event) { dispatch(accounts.act(event)); },
  gitThere: gitThere.pass,
  gitUpdated(event) { dispatch(gitApi.updated(event)); },
  gitOutput: event => gitApi.output(event),
  gitMessage: event => gitApi.message(event),
  gitAsk(event) { dispatch(gitApi.ask(event)); },
  timeline: timeline.handle,
  reviewComment(event) { dispatch(reviews.handle(event)); },
  multiDiffText(event) { dispatch(multiDiff.events.multiDiffText(event)); },
  multiDiffList(event) { multiDiff.events.multiDiffList(event); },
  openMultiDiffPair(event) { dispatch(multiDiff.events.openMultiDiffPair(event)); },
  timelineMenuCommand: menuCommand(timeline.menuArguments),
  fileDecorations: fileDecorations.observe,
  cancelProgress(event) {
    if (browserNetwork.cancelProgress(event.id) || managed.cancelProgress(event.id)) return;
    if (semantic.cancelProgress(event.id) || embeddings.cancelProgress(event.id)) return;
    if (speech.cancelProgress(event.id) || related.cancelProgress(event.id)) return;
    if (debug.cancelProgress(event.id)) return;
    if (mcp.cancelProgress(event.id) || tasks.cancelProgress(event.id) || docs.cancelProgress(event.id)) return;
    if (!downloads.cancel(event.id) && !profiles.cancelProgress(event.id)) return ui.events.cancelProgress(event);
  },
  async tabs(event) {
    menus.setMergeEditor(!!event.mergeEditor);
    multiDiff.attach(event.tabs);
    await tabs.sync(event);
    await diff.sync(event, multiDiff.listed());
    custom.comparisons.sync(event.tabs);
    scm.lists.follow(event.tabs);
    await notebooks.syncEditors(event);
  },
  showContributedView(event) { dispatch(showContributedView(event)); },
  appLink({ url }) { dispatch(ui.openExternal(URI.parse(url, true))); },
  webviewLink({ id, href }) {
    const uri = ui.panels.link(id, href);
    if (!uri) return;
    if (uri.scheme === 'mailto') return dispatch(ui.openExternal(uri, href, true));
    const open = (link, original) => openers.open(link, original, { allowContributedOpeners: true, clicked: true });
    dispatch(openWelcomeLink(href, execute, open));
  },
  ...pageMenus,
  walkthroughOpened(event) { dispatch(walkthroughs.opened(event)); },
  welcomeLink({ href }) { dispatch(openWelcomeLink(href, (id, args) => events.command({ id, args }), openers.open)); },
  treeAction(event) { dispatch(trees.act(event)); },
  // Extensions may look something up or ask somebody before they answer.
  tip(event) { dispatch(tips(event)); },
  panelFocus(event) {
    const open = [event.tree, event.secondaryTree, event.belowTree].flat();
    walkthroughs.seen(open);
    dispatch(trees.focus(...open));
    return ui.events.panelFocus(event);
  },
  scm(event) { dispatch(scm.action(event)); },
  scmGutter: scm.quick.info.gutter,
  testing(event) { dispatch(testing.action(event)); },
  notebook: notebooks.handle,
  task: tasks.handle, cancelInput: inputs.cancel, terminal: terminals.handle, defaultShell,
  // A contributed view retains the text editor context just as it would
  // when opened in a sidebar. A standalone webview panel takes it over.
  blur() { if (!ui.isViewFocused() && !diff.active()) return docs.events.blur(); },
  result: reply => requests.get(reply.requestId)?.(reply),
  // Commands may wait for responses from the same pipe. Never block the
  // state queue on them. Document updates are ordered before the next result.
  virtualWrite(event) { dispatch(docs.virtual.write(event)); },
  virtualRevert(event) { dispatch(docs.virtual.revert(event)); },
  playground(event) { dispatch(docs.virtual.practice(event.texts)); },
  showText(event) { dispatch(docs.virtual.showText(event)); },
  restoreWebviews({ panels }) {
    const owners = new Set(init.extensions.allExtensions.map(item => item.identifier.value.toLowerCase()));
    for (const draft of panels) {
      if (owners.has(draft.owner)) dispatch(ui.panels.restore(draft, activate, dispatch));
    }
  },
  customRecovery(event) { dispatch(custom.restore(event)); },
  openEditor(event) { dispatch(custom.open(event)); },
  reopenEditors({ files }) { dispatch(custom.reopen(files)); },
  async guessEncoding({ path }) {
    send({ type: 'guessedEncoding', path, encoding: await encodings.guess(path).catch(() => undefined) });
  },
  customMoved(event) { custom.moved(event); },
  compareCustom(event) { dispatch(custom.comparisons.compare(event)); },
  // Another editor for a comparison that only an extension can read.
  compareAs({ original, modified, title, viewType, insteadOf }) {
    dispatch(diff.show([URI.parse(original, true), URI.parse(modified, true), title], undefined, { viewType, insteadOf }));
  },
  // A place that a language found in a text of an extension.
  openText({ uri, line, character, column, preview }) {
    const at = { startLineNumber: line + 1, startColumn: character + 1, endLineNumber: line + 1, endColumn: character + 1 };
    const target = URI.parse(uri, true);
    const options = { position: column, pinned: !preview, selection: at };
    dispatch(isCell(uri) ? notebooks.showCell(target, options) : docs.show(target, options));
  },
  customNavigation(event) { dispatch(custom.navigation(event)); },
  customAction(event) { dispatch(Promise.resolve(custom.run(event))); },
  command({ id, args, resource, resources, resourceUri, run }) {
    // Only native actions enter the manual flow. Requests made through
    // workspace.openTunnel always carry the requesting extension's identity.
    const done = (() => {
      if (tunnels.commands.has(id) && !gate.closes('ports')) return tunnels.commands.get(id)();
      if (id === checkManaged && managed.commands.length) return managed.run();
      if (speech.handles(id)) return speech.run(id);
      if (mcp.handles(id)) return mcp.run(id);
      if (id === shareCommand) return share.share(true);
      const files = resources ? [resources.map(path => fileUri(path))] : [];
      return execute(id, resourceUri ? [URI.parse(resourceUri, true)] : resource ? [fileUri(resource), ...files] : args);
    })();
    // One of several commands of a key. The window goes on after it.
    dispatch(run === undefined ? done : Promise.resolve(done).then(
      () => send({ type: 'commandRan', run }),
      error => send({ type: 'commandRan', run, error: error?.message ?? String(error) })));
  },
  typed(event) { dispatch(typing.typed(event)); },
  explorerMenu: menus.explorer,
  dropFiles(event) { dispatch(docs.drop(event)); },
  prepareCopy: docs.prepareCopy, clearCopy: docs.clearCopy,
  automaticPaste(event) { dispatch(docs.automaticPaste(event)); },
  changeTransfer(event) { dispatch(docs.changeTransfer(event)); },
  stopTransfer() { dispatch(docs.stopTransfer()); },
  editorTitleCommand: menuCommand(menus.titleArguments),
  groupTitles: event => menus.setGroups(event.tabs), groupTitleCommand: menuCommand(menus.groupArguments),
  notebookToolbarCommand: menuCommand(menus.notebookArguments),
  notebookCellCommand: menuCommand(menus.notebookCellArguments),
  menuPlaces: event => menus.setPlaces(event.places), placeCommand: menuCommand(menus.placeArguments),
  lineMenu: menus.line, lineCommand: menuCommand(menus.lineArguments),
  tabMenu: menus.tab,
  tabCommand(event) {
    const args = menus.tabArguments(event);
    if (args) dispatch(execute(event.command, args));
  },
  prepareFileOperation(event) { dispatch(docs.prepareExplorer(event)); },
  fileOperation: event => fileOperation(ext, event),
  colorTheme(event) { dispatch(themes.apply(event)); },
  previewThemeFile(event) { themes.preview(event); },
  generateColorTheme(event) { dispatch(themes.generate(event)); },
  format({ path, part, choose }) { dispatch(docs.format(path, part, choose ? 'choose' : 'offer')); },
  formatPasted(event) { dispatch(docs.formatting.formatPasted(event)); },
  prepareSave(event) { dispatch(docs.saves.prepare(event)); },
  cancelSave: docs.saves.cancel,
  hierarchy(event) { dispatch(docs.hierarchies.browse(event)); },
  language(event) { dispatch(docs.language(event, debug)); },
  cancelLookup({ id }) { docs.cancelLookup(id); },
  segmentWords({ id, locales, lines }) { send({ type: 'wordSegments', id, lines: wordSegments(locales, lines) }); },
  releaseHovers: event => docs.hovers.release(event),
  hoverVerbosity(event) { dispatch(docs.hovers.verbosity(event)); },
  codeActions(event) { dispatch(docs.codeActions.count(event)); },
  renameSuggestions(event) { dispatch(docs.renameSuggestions.invoke(event)); },
  debug(event) { dispatch(debug.action(event)); },
  workspaceSymbols(event) { dispatch(docs.workspaceSymbols.request(event)); },
  resolveWorkspaceSymbol(event) { dispatch(docs.workspaceSymbols.resolve(event)); },
  dismissWorkspaceSymbols: docs.workspaceSymbols.dismiss,
  documentLinks(event) { dispatch(docs.documentLinks.request(event)); },
  dismissDocumentLinks: docs.documentLinks.dismiss,
  runDocumentLink(event) { dispatch(docs.documentLinks.run(event)); },
  documentHighlights(event) { dispatch(docs.documentHighlights.request(event)); },
  dismissDocumentHighlights: docs.documentHighlights.dismiss,
  linkedEditing(event) { dispatch(docs.linkedEditing.request(event)); },
  dismissLinkedEditing: docs.linkedEditing.dismiss,
  documentColors(event) { dispatch(docs.documentColors.request(event)); },
  dismissDocumentColors: docs.documentColors.dismiss,
  colorPresentations(event) { dispatch(docs.documentColors.present(event)); },
  semanticTokens(event) { dispatch(docs.semanticTokens.request(event)); },
  inspectTokens(event) { dispatch(docs.inspectTokens(event)); },
  grammarLog({ path }) { docs.logGrammars(path); },
  conditions({ values }) { menus.setGiven(values); },
  rowCommand(event) { dispatch(rowPlaces.run(event)); },
  rowMenu(event) { dispatch(rowPlaces.ask(event)); },
  messageAction(event) { dispatch(scm.runInField(event)); },
  userConditions({ rules }) { menus.setRules(rules); },
  contextKeys() { send({ type: 'contextKeys', values: menus.contexts() }); },
  storedKeys() { send({ type: 'storedKeys', items: profileStorage.list() }); },
  startupInfo: runtime.startup,
  runtimeInfo: runtime.info,
  systemInfo() { send(systemInfo(CODE_OSS_VERSION)); },
  hostProfile(event) { dispatch(profiler.action(event)); },
  pulse({ id }) { send({ type: 'pulse', id }); },
  dismissSemanticTokens: docs.semanticTokens.dismiss,
  unpairedBrackets(event) { dispatch(docs.unpairedBrackets.request(event)); },
  dismissUnpairedBrackets: docs.unpairedBrackets.dismiss,
  foldingRanges(event) { dispatch(docs.folding.request(event)); },
  dismissFolding: docs.folding.dismiss,
  codeLenses(event) { dispatch(docs.codeLenses.request(event)); },
  dismissCodeLenses: docs.codeLenses.dismiss,
  runCodeLens(event) { dispatch(docs.codeLenses.run(event)); },
  inlayHints(event) { dispatch(docs.inlayHints.request(event)); },
  dismissInlayHints: docs.inlayHints.dismiss,
  aimInlayHint(event) { dispatch(docs.inlayHints.aim(event)); },
  pressInlayHint(event) { dispatch(docs.inlayHints.press(event)); },
  selectionRanges(event) { dispatch(docs.selectionRanges.request(event)); },
  dismissSelectionRanges: docs.selectionRanges.dismiss,
  documentSymbols(event) { dispatch(docs.documentSymbols.request(event, custom.symbolTarget(event))); },
  dismissDocumentSymbols: docs.documentSymbols.dismiss,
  stickyOutline(event) { dispatch(docs.documentSymbols.observe(event)); },
  dismissStickyOutline: docs.documentSymbols.removeOutline,
  outline(event) { dispatch(docs.documentSymbols.observe({ ...event, view: true })); },
  dismissOutline() { docs.documentSymbols.removeOutline({ view: true }); },
  crumbs(event) { dispatch(docs.documentSymbols.observe({ ...event, view: 'crumbs' })); },
  dismissCrumbs({ session }) { docs.documentSymbols.removeOutline({ session, view: 'crumbs' }); },
  signature(event) { dispatch(docs.signatures.request(event)); },
  dismissSignature: docs.signatures.dismiss,
  inlineCompletions(event) { dispatch(docs.inline.complete(event)); },
  acceptInlineCompletion(event) { dispatch(docs.inline.accept(event)); },
  jumpedInlineCompletion(event) { dispatch(docs.inline.jumped(event)); },
  cancelPlaces: docs.stopLookup,
  shownInlineCompletion: docs.inline.shown,
  dismissInlineCompletions: docs.inline.dismiss,
  snippetTransform(event) { send(transformPlaceholders(event)); },
  complete(event) { dispatch(docs.completions.complete(event)); },
  acceptCompletion(event) { dispatch(docs.completions.accept(event)); },
  dismissCompletion: docs.completions.dismiss,
  completionDetails(event) { dispatch(docs.completions.details(event)); },
  snippetPrefixes(event) { dispatch(docs.completions.prefixes(event)); },
};
if (runTests) runTests(ext.ExtHostExtensionService).then(code => send({ type: 'testsEnded', code }));
const wholeText = createDocumentTexts();
const input = createInterface({ input: process.stdin, crlfDelay: Infinity });
for await (const line of input) {
  try {
    const event = wholeText(JSON.parse(line));
    if (!Object.hasOwn(events, event.type)) throw new Error('Unknown workbench event ' + event.type);
    if (gate.drops(event.type)) continue;
    // Problems that extensions had for the file go while it closes.
    if (event.type === 'close') tasks.closed(event.path);
    await events[event.type](event);
    if (['document', 'tabs', 'close', 'virtualChanged'].includes(event.type)) {
      editorInsets.sync();
      testing.opened();
    }
    if (['document', 'tabs', 'close', 'blur', 'save', 'panelFocus'].includes(event.type)) custom.invalidate();
    if (['document', 'tabs', 'close', 'blur', 'save'].includes(event.type)) scm.quick.info.schedule();
    if (event.type === 'save' && gate.isOpen('MainThreadDebugService')) debug.saved(event.path);
    speech.observe();
    share.observe();
    reviews.observe();
    menus.changed();
    if (gate.isOpen('MainThreadDebugService')) debug.refreshLanguages();
  } catch (error) { report(error); }
}
// Commands already dispatched may finish without a client, but outstanding
// native requests can no longer be answered. Keep teardown bounded.
disconnected = true;
profiler.rest();
dispatch(tunnels.shutdown());
managed.cancel();
downloads.shutdown();
power.shutdown();
semantic.cancel();
speech.cancel();
mcp.shutdown();
watchers.shutdown();
settings.stop();
custom.shutdown();
ui.panels.shutdown();
gitExtension.shutdown();
identity.cancel();
share.shutdown();
openers.shutdown();
editorInsets.shutdown();
reviews.shutdown();
profiles.shutdown();
dataChannels.shutdown();
docs.cancelQueries();
languageModelTools.shutdown();
embeddings.shutdown();
related.shutdown();
languageModels.shutdown();
const ended = tasks.shutdown();
scm.shutdown();
testing.shutdown();
timeline.shutdown();
trees.shutdown();
notebooks.shutdown();
for (const finish of requests.values()) finish();
await browsers.shutdown();
await terminals.shutdown().catch(report);
await debug.shutdown()?.catch(report);
await Promise.race([Promise.allSettled(pending), delay(250, null, { ref: false })]);
stopped = hosts.stop('Workbench disconnected');
await there?.shutdown();
// A program that still ran would keep its folder in use.
await Promise.race([ended, delay(2000, null, { ref: false })]);
host.terminate('Workbench disconnected');
