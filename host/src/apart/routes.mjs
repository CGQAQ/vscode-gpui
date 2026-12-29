// The workbench talks to several extension hosts as if there was one. These
// tables tell which host a call is for, and which host owns what it registers.
import { hostOf } from './role.mjs';

/** For each kind of thing with a name, such as a command, the host that registered it. */
export function createOwners() {
  const kinds = new Map();
  const names = kind => kinds.get(kind) ?? kinds.set(kind, new Map()).get(kind);
  return {
    set(kind, name, host) { names(kind).set(name, host); },
    get: (kind, name) => names(kind).get(name) ?? 0,
    /** Another host may have the name by now. */
    drop(kind, name, host) { if (names(kind).get(name) === host) names(kind).delete(name); },
    has: (kind, name) => names(kind).has(name),
    of: (kind, host) => [...names(kind)].filter(([, owner]) => owner === host).map(([name]) => name),
    leave(host) { for (const map of kinds.values()) for (const [name, owner] of map) if (owner === host) map.delete(name); },
  };
}

// Each returns what takes it back, for when the workbench refuses the call.
const adds = (kind, pick = name => name) => (owners, host, args) => {
  const name = pick(...args), known = owners.has(kind, name), before = owners.get(kind, name);
  owners.set(kind, name, host);
  return () => known ? owners.set(kind, name, before) : owners.drop(kind, name, host);
};
const drops = (kind, pick = name => name) => (owners, host, args) => { owners.drop(kind, pick(...args), host); };
const second = (_, name) => name;
const vendorOf = name => String(name).split('/', 1)[0];
// Identifiers of tests start with the one of their controller.
const controllerOf = id => String(id).split('\0', 1)[0];

/** What the calls of an extension host say about what belongs to it. */
const registers = {
  MainThreadCommands: { $registerCommand: adds('command'), $unregisterCommand: drops('command') },
  MainThreadTreeViews: { $registerTreeViewDataProvider: adds('tree'), $disposeTree: drops('tree') },
  MainThreadStatusBar: { $setEntry: adds('status'), $disposeEntry: drops('status') },
  MainThreadWebviewPanels: {
    $createWebviewPanel: adds('webview', second),
    $registerSerializer: adds('panel'), $unregisterSerializer: drops('panel'),
  },
  MainThreadWebviewViews: { $registerWebviewViewProvider: adds('webviewView', second), $unregisterWebviewViewProvider: drops('webviewView') },
  MainThreadCustomEditors: {
    $registerTextEditorProvider: adds('editor', second), $registerCustomEditorProvider: adds('editor', second),
    $unregisterEditorProvider: drops('editor'),
  },
  MainThreadAuthentication: {
    $registerAuthenticationProvider: adds('accounts', ({ id }) => id), $unregisterAuthenticationProvider: drops('accounts'),
    $registerDynamicAuthenticationProvider: adds('accounts', ({ id, providerId }) => providerId ?? id),
  },
  MainThreadUriOpeners: { $registerUriOpener: adds('opener'), $unregisterUriOpener: drops('opener') },
  MainThreadProfileContentHandlers: { $registerProfileContentHandler: adds('profile'), $unregisterProfileContentHandler: drops('profile') },
  // Several may have the same name, so the host stays when one of them goes.
  MainThreadTimeline: { $registerTimelineProvider: adds('timeline', ({ id }) => id) },
  MainThreadLanguageModels: { $registerLanguageModelProvider: adds('model'), $unregisterProvider: drops('model') },
  MainThreadLanguageModelTools: {
    $registerTool: adds('tool'), $registerToolWithDefinition: adds('tool', (_, { id }) => id), $unregisterTool: drops('tool'),
    $invokeTool: adds('toolCall', ({ callId }) => callId),
  },
  MainThreadTesting: { $registerTestController: adds('tests'), $unregisterTestController: drops('tests') },
  MainThreadTerminalService: {
    $createTerminal: adds('ownTerminal'),
    $registerProfileProvider: adds('terminalProfile'), $unregisterProfileProvider: drops('terminalProfile'),
    $registerCompletionProvider: adds('terminalWords'), $unregisterCompletionProvider: drops('terminalWords'),
    $registerQuickFixProvider: adds('terminalFix'), $unregisterQuickFixProvider: drops('terminalFix'),
  },
  MainThreadTask: { $registerTaskSystem: adds('taskSystem') },
  MainThreadMcp: { $upsertMcpCollection: adds('mcp', ({ id }) => id), $deleteMcpCollection: drops('mcp') },
  MainThreadDebugService: {
    $registerDebugTypes(owners, host, [types]) { for (const type of types) owners.set('debugType', type, host); },
    $registerDebugVisualizer: adds('visualizer'), $registerDebugVisualizerTree: adds('visualizerTree'),
  },
  MainThreadQuickOpen: { $show: adds('list', () => 'open'), $input: adds('input', () => 'open') },
  MainThreadTunnelService: { $setTunnelProvider: adds('tunnels', () => 'all'), $setRemoteTunnelService: adds('portFinder', () => 'all') },
};

/** Notes what a call of a host registers or gives up. */
export function register(owners, host, service, method, args) {
  return registers[service]?.[method]?.(owners, host, args);
}

// Only the first host speaks for these: it runs programs, and it started first.
const ofFirst = {
  MainThreadTerminalService: ['$registerProcessSupport'], MainThreadTask: ['$registerSupportedExecutions', '$registerTaskSystem'],
  MainThreadExtensionService: ['$setPerformanceMarks'], MainThreadTunnelService: ['$setRemoteTunnelService'],
};
const stops = {
  $stopSendingDataEvents: '$startSendingDataEvents', $stopSendingCommandEvents: '$startSendingCommandEvents',
  $stopLinkProvider: '$startLinkProvider', $stopHearingShells: '$startHearingShells', $unsubscribeFromDiffs: '$subscribeToDiffs',
};

/** Whether the workbench must hear a call. One host may not turn off what another still needs. `far` runs on another computer and speaks for its system. */
export function createFilter(far) {
  const wanted = new Map(Object.values(stops).map(start => [start, new Set()])), types = new Map();
  return {
    allows(host, service, method) {
      // A host that has seen a debug session would get only its ID from then on, and so would the others.
      if (method === '$sessionCached') return false;
      if (host && ofFirst[service]?.includes(method) && !(host === far && ['MainThreadTask', 'MainThreadTunnelService'].includes(service))) return false;
      wanted.get(method)?.add(host);
      const needed = wanted.get(stops[method]);
      return !needed || (needed.delete(host), !needed.size);
    },
    /** The workbench wants the types of debuggers of all hosts at once. */
    debugTypes: (host, found) => [...types.set(host, found).values()].flat(),
    leave(host) {
      types.delete(host);
      for (const hosts of wanted.values()) hosts.delete(host);
    },
  };
}

// The answers of all hosts together.
const lists = answers => answers.flatMap(answer => answer ?? []);
const first = answers => answers.find(answer => answer !== undefined && answer !== null);
const edits = answers => {
  const found = answers.filter(Boolean);
  return !found.length ? undefined : { ...found[0], edit: { ...found[0].edit, edits: lists(found.map(({ edit }) => edit?.edits)) },
    extensionNames: lists(found.map(({ extensionNames }) => extensionNames)) };
};
const nothing = () => undefined;

/** Stands for the extension that somebody works on. Its tests run beside it. */
export const TESTED = '*tested';

const every = { every: true };
const joined = join => ({ every: true, join });
const at = (kind, pick = name => name) => (owners, args) => ({ host: owners.get(kind, pick(...args)) });
/** The page of a provider belongs to the host of the provider. */
const page = (kind, handle, name) => (owners, args) => {
  const host = owners.get(kind, args[name]);
  owners.set('webview', args[handle], host);
  return { host };
};
const perController = (owners, [requests]) => ({ split: requests.map(({ controllerId }) => owners.get('tests', controllerId)) });
const voice = (owners, [handle, session]) => {
  const host = hostOf(handle);
  owners.set('voice', session, host);
  return { host };
};

/** Calls that need more than the usual rules. The entry `*` is for all others of a service. */
const targets = {
  ExtHostCommands: { '*': at('command') },
  ExtHostTreeViews: { $releaseDragOperation: every, '*': at('tree') },
  ExtHostStatusBar: { $provideTooltip: at('status') },
  ExtHostWebviews: { '*': at('webview') },
  ExtHostWebviewPanels: {
    $onDidDisposeWebviewPanel: at('webview'), $onDidChangeWebviewPanelViewStates: every, $deserializeWebviewPanel: page('panel', 0, 1),
  },
  ExtHostWebviewViews: { $resolveWebviewView: page('webviewView', 0, 1), '*': at('webview') },
  ExtHostCustomEditors: {
    $resolveCustomEditor: page('editor', 1, 2),
    $onMoveCustomEditor: at('editor', (_handle, _resource, type) => type),
    $captureCustomTextEditorViewState: at('webview'), $restoreCustomTextEditorViewState: at('webview'),
    $releaseCustomTextEditorViewState: at('webview'), $revealCustomTextEditorRange: at('webview'),
    $disposeCustomTextEditorNavigation: at('webview'),
    '*': at('editor', second),
  },
  ExtHostAuthentication: { $onDidChangeAuthenticationSessions: every, $onDidUnregisterAuthenticationProvider: every,
    $onDidChangeDynamicAuthProviderTokens: every, $registerDynamicAuthProvider: nothing, $registerXaaAuthProvider: nothing,
    '*': at('accounts') },
  ExtHostUriOpeners: { '*': at('opener') },
  ExtHostProfileContentHandlers: { '*': at('profile') },
  ExtHostTimeline: { '*': at('timeline') },
  ExtHostNotebookRenderers: { '*': every },
  // The first number belongs to the host of the provider, which comes second.
  ExtHostNotebook: { $releaseNotebookCellStatusBarItems: (_, [, handle]) => ({ host: hostOf(handle) }) },
  ExtHostChatProvider: {
    $provideLanguageModelChatInfo: at('model'), $startChatRequest: at('model', vendorOf), $provideTokenLength: at('model', vendorOf),
    $cancelLanguageModelChatRequest: every,
  },
  ExtHostLanguageModelTools: {
    $invokeTool: at('tool', ({ toolId }) => toolId), $prepareToolInvocation: at('tool'), $countTokensForInvocation: at('toolCall'),
  },
  ExtHostTesting: {
    $runControllerTests: perController, $startContinuousRun: perController, $syncTests: joined(nothing),
    $expandTest: at('tests', controllerOf), $getCodeRelatedToTest: at('tests', controllerOf),
    $configureRunProfile: at('tests'), $refreshTests: at('tests'),
    $getCoverageDetails: { ...joined(lists), strict: true }, $getTestsRelatedToCode: joined(lists), $provideTestFollowups: joined(lists), '*': every,
  },
  ExtHostTerminalService: {
    $acceptTerminalOpened(owners, [id, own]) {
      if (own) owners.set('terminal', id, owners.get('ownTerminal', own));
      return every;
    },
    // The terminal of a task has no owner. Hosts that don't know it just wait for it.
    $startExtensionTerminal: (owners, [id]) => owners.has('terminal', id) ? { host: owners.get('terminal', id) } : every,
    $provideLinks: joined(lists), $activateLink: (_, [, link]) => ({ host: hostOf(link) }),
    $createContributedProfileTerminal: at('terminalProfile'), $provideTerminalQuickFixes: at('terminalFix'),
    $releaseTerminalQuickFixes: every, $provideTerminalCompletions: at('terminalWords'), $provideShellCompletions: at('terminalWords'),
  },
  ExtHostTerminalShellIntegration: { '*': every },
  ExtHostMcp: { $resolveMcpLaunch: at('mcp'), $waitForInitialCollectionProviders: joined(nothing) },
  ExtHostDebugService: {
    $startDASession(owners, [handle, session]) {
      const host = owners.get('debugType', session.type);
      owners.set('debugAdapter', handle, host);
      owners.set('debugSession', session.id, host);
      return { host };
    },
    $runInTerminal: at('debugSession', (_, session) => session),
    $sendDAMessage: at('debugAdapter'), $stopDASession: at('debugAdapter'),
    // An extension may still write something to the console.
    $acceptDebugSessionTerminated: joined(nothing),
    $provideDebugVisualizers: at('visualizer'), $getVisualizerTreeItem: at('visualizerTree'),
    $getVisualizerTreeItemChildren: at('visualizerTree'), $disposeDebugVisualizers: (_, [ids]) => ({ host: hostOf(ids[0]) }),
  },
  ExtHostQuickOpen: { $onItemSelected: at('list', () => 'open'), $validateInput: at('input', () => 'open') },
  ExtHostSpeech: {
    $createSpeechToTextSession: voice, $createTextToSpeechSession: voice, $createKeywordRecognitionSession: voice, $synthesizeSpeech: at('voice'),
    $cancelSpeechToTextSession: at('voice'), $cancelTextToSpeechSession: at('voice'), $cancelKeywordRecognitionSession: at('voice'),
  },
  // Only one host has the terminal of the task, but it may fail to open it.
  ExtHostTask: { $onDidStartTask: { ...joined(nothing), strict: true }, $resolveVariables: at('taskSystem', ({ scheme }) => scheme) },
  ExtHostTunnelService: {
    $forwardPort: at('tunnels', () => 'all'), $registerCandidateFinder: at('portFinder', () => 'all'), $closeTunnel: every,
    $providePortAttributes: (_, [handles]) => ({ groups: Map.groupBy(handles, hostOf), join: lists }),
  },
  ExtHostDataChannels: { $createLinkPresentationWatcher: (_, [, provider]) => ({ host: hostOf(provider) }), $disposeLinkPresentationWatcher: every },
  ExtHostExtensionService: { $activateByEvent: joined(nothing), $extensionTestsExecute: at('extension', () => TESTED), $activate: at('extension', ({ value }) => value.toLowerCase()) },
  ExtHostGitExtension: { $isGitExtensionAvailable: at('extension', () => 'vscode.git'), $openRepository: at('extension', () => 'vscode.git') },
  ExtHostSearch: { $clearCache: every },
  // Whoever writes a setting goes on when all extensions know it. One that connects to
  // another computer may write settings before the host over there runs.
  ExtHostConfiguration: { $acceptConfigurationChanged: { ...joined(nothing), running: true } },
  ExtHostFileSystemEventService: { $onWillRunFileOperation: joined(edits) },
  // Each one may change the document, so the next one has to see that first.
  ExtHostDocumentSaveParticipant: { $participateInSave: { ...joined(lists), inTurn: true } },
  ExtHostNotebookDocumentSaveParticipant: { $participateInSave: { ...joined(lists), inTurn: true } },
  ExtHostWorkspace: {
    $handleTextSearchResult: (_, [, request]) => ({ host: hostOf(request) }),
    $onWillCreateEditSessionIdentity: joined(nothing), $getEditSessionIdentifier: joined(first),
    $provideEditSessionIdentityMatch: joined(first), $provideCanonicalUri: joined(first),
  },
};

/**
 * Where a call goes: to one `host`, to `every` host, or with `split` one part
 * of the first argument to each. News, such as a change of a document, is for all.
 */
export function route(owners, service, method, args) {
  const rule = targets[service]?.[method] ?? targets[service]?.['*'];
  if (typeof rule === 'function') return rule(owners, args) ?? { host: 0 };
  if (rule) return rule;
  const host = hostOf(args[0]);
  if (host) return { host };
  return /^\$(accept|on|init|set|will)[A-Z]/i.test(method) ? every : { host: 0 };
}
