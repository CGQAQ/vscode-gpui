// Extensions in a window that the user does not trust. Only what an extension
// says about itself lets it run there. The workbench doesn't start anything
// for it: no tasks, debuggers, terminals, tests or notebooks.

const LEVELS = [true, false, 'limited'];
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);

/**
 * How this window treats extensions. The app sets the variable for a folder
 * that is not trusted. What can't be read must never count as trusted.
 */
export function readMode(text) {
  if (text === undefined) return { restricted: false, trusted: true };
  const { support, inside, remote, granted = false } = JSON.parse(text);
  if (!isObject(support) || !Array.isArray(inside) || !inside.every(Number.isSafeInteger) || !['string', 'undefined'].includes(typeof remote) || typeof granted !== 'boolean') {
    throw new Error('Expected how extensions run in Restricted Mode');
  }
  // `restricted` stays when the user trusts the folder. Then only a new host opens the rest.
  // Trust in a folder of another computer allows nothing here, so it has a name of its own.
  return { restricted: true, trusted: false, support, inside, remote, granted };
}

/** Whether an extension runs in Restricted Mode: `true`, `false` or `'limited'`. */
export function supports(manifest, wishes = {}) {
  // There is nothing to run.
  if (!manifest.main && !manifest.browser) return true;
  const id = `${manifest.publisher}.${manifest.name}`.toLowerCase();
  const wish = Object.entries(wishes).findLast(([key]) => key.toLowerCase() === id)?.[1];
  if (isObject(wish) && LEVELS.includes(wish.supported) && (wish.version === undefined || wish.version === manifest.version)) {
    return wish.supported;
  }
  const declared = manifest.capabilities?.untrustedWorkspaces?.supported;
  return declared === true || declared === 'limited' ? declared : false;
}

/**
 * What Restricted Mode does with each of these extensions, by ID. `off` says
 * why one doesn't run, and `by` which other one it waits for. An extension
 * that isn't in the result runs as always.
 */
export function restrict(items, { restricted, support, inside, remote }) {
  const found = new Map();
  if (!restricted) return found;
  const idOf = item => item.info.id.toLowerCase();
  if (remote !== undefined) return elsewhere(items, remote, idOf);
  for (const item of items) {
    const { description, label } = item;
    const level = supports(description, support);
    const said = level !== true && description.capabilities?.untrustedWorkspaces?.description;
    const text = typeof said === 'string' ? label(said).slice(0, 1000) : undefined;
    // The folder itself may not bring along code that runs before it is trusted.
    if (!description.isBuiltin && inside.includes(item.rootIndex)) found.set(idOf(item), { off: 'folder' });
    else if (level === false) found.set(idOf(item), { off: 'trust', text });
    else if (level === 'limited') found.set(idOf(item), { text });
  }
  const runs = new Set(items.map(idOf).filter(id => !found.get(id)?.off));
  for (let changed = true; changed;) {
    changed = false;
    for (const item of items) {
      const needs = item.description.extensionDependencies;
      const by = Array.isArray(needs) ? needs.find(id => typeof id === 'string' && !runs.has(id.toLowerCase())) : undefined;
      if (!by || !runs.delete(idOf(item))) continue;
      found.set(idOf(item), { off: 'dependency', by });
      changed = true;
    }
  }
  return found;
}

/**
 * The folder is on another computer, where no extension runs yet. Here runs
 * only what finds the way there, whatever it says about trust, as in VS Code.
 */
function elsewhere(items, authority, idOf) {
  const byId = new Map(items.map(item => [idOf(item), item]));
  const wanted = new Set(items.filter(item => reaches(item.description, authority)).map(idOf));
  for (const id of wanted) {
    const needs = byId.get(id)?.description.extensionDependencies;
    if (Array.isArray(needs)) for (const id of needs) if (typeof id === 'string') wanted.add(id.toLowerCase());
  }
  const runs = ({ main, browser }) => main || browser;
  return new Map(items.filter(item => runs(item.description) && !wanted.has(idOf(item))).map(item => [idOf(item), { off: 'remote' }]));
}

/** Whether an extension says that it knows such computers. One can lie behind another, as in `box+a@ssh+b`. */
function reaches({ activationEvents }, authority) {
  return Array.isArray(activationEvents) && authority.split(/@|%40/).some(part =>
    activationEvents.includes('onResolveRemoteAuthority:' + part.split('+', 1)[0]));
}

// `TerminalExitReason.Process`
const ENDED = 2;
const nothing = () => {};
const list = () => [];

// The services that extensions keep. What they show or change belongs to the
// editor. Those that care about trust ask for it themselves.
const OPEN = new Set([
  'AiEmbeddingVector', 'AiRelatedInformation', 'AiSettingsSearch', 'Authentication', 'BulkEdits', 'Clipboard', 'Commands',
  'Comments', 'Configuration', 'Console', 'CustomEditors', 'DataChannels', 'Decorations', 'Diagnostics', 'Dialogs',
  'DocumentContentProviders', 'DocumentDiff', 'Documents', 'DownloadService', 'EditorInsets', 'EditorTabs', 'Embeddings',
  'Errors', 'ExtensionService', 'FileSystem', 'FileSystemEventService', 'LabelService', 'LanguageFeatures',
  'LanguageModelTools', 'LanguageModels', 'Languages', 'Localization', 'Logger', 'MessageService', 'OutputService', 'Power',
  'ProfileContentHandlers', 'Progress', 'QuickDiff', 'QuickOpen', 'SCM', 'Search', 'SecretState', 'Share', 'Speech',
  'StatusBar', 'Storage', 'Telemetry', 'TextEditors', 'Timeline', 'TreeViews', 'UriOpeners', 'Urls', 'WebviewPanels',
  'WebviewViews', 'Webviews', 'Window', 'Workspace',
].map(name => 'MainThread' + name));

// The others are closed. An extension may register something with them, but
// nobody asks for it. These calls want an answer.
const answers = ({ refuse, terminal }) => ({
  MainThreadTask: {
    $fetchTasks: list, $createTaskId: refuse('tasks'), $getTaskExecution: refuse('tasks'), $executeTask: refuse('tasks'),
  },
  MainThreadDebugService: { $startDebugging: refuse('debug', false), $customDebugAdapterRequest: refuse('debug') },
  MainThreadTerminalService: { $createTerminal: terminal },
  MainThreadTesting: { $runTests: refuse('tests'), $getCoverageDetails: list },
  MainThreadNotebookDocuments: {
    $tryCreateNotebook: refuse('notebooks'), $tryOpenNotebook: refuse('notebooks'), $trySaveNotebook: refuse('notebooks'),
  },
  MainThreadNotebookEditors: { $tryShowNotebookDocument: refuse('notebooks') },
  MainThreadNotebookRenderers: { $postMessage: () => false },
  MainThreadBrowsers: { $openBrowserTab: refuse('browser'), $startCDPSession: refuse('browser') },
  MainThreadTunnelService: { $openTunnel: refuse('ports'), $getTunnels: list, $hasTunnelProvider: () => false },
  MainThreadBrowserTunnelProxy: { $openNetworkConnection: refuse('ports') },
});

const TEXTS = {
  tasks: "Extensions can't run tasks in Restricted Mode.",
  debug: "Extensions can't start debugging in Restricted Mode.",
  terminals: "Extensions can't open terminals in Restricted Mode.",
  tests: "Extensions can't run tests in Restricted Mode.",
  notebooks: "Extensions can't open notebooks in Restricted Mode.",
  browser: "Extensions can't open browser tabs in Restricted Mode.",
  ports: "Extensions can't forward ports in Restricted Mode.",
};
const THERE = ' in a folder of another computer yet.';
const LATER = ' You trust this folder now, so restart the extensions first.';

// What the workbench tells the parts that are closed.
const DROPPED = new Set([
  'task', 'cancelInput', 'debug', 'testing', 'terminal', 'notebook', 'notebookToolbarCommand', 'notebookCellCommand',
  'browserTabs', 'gitUpdated', 'gitOutput', 'gitMessage', 'gitAsk', 'customRecovery',
]);

/** Keeps the closed parts closed as long as this host runs, even if the user trusts the folder meanwhile. */
export function createGate(mode, { ext, send }) {
  const { restricted } = mode;
  // In a remote window, only the extension that finds the computer runs. It
  // may carry the connection itself.
  const isOpen = name => !restricted || OPEN.has(name) || (mode.remote !== undefined && name === 'MainThreadManagedSockets');
  let sequence = 0;
  const say = what => {
    const known = mode.remote === undefined ? TEXTS[what] : TEXTS[what].replace(' in Restricted Mode.', THERE);
    const text = known + (mode.trusted ? LATER : '');
    send({ type: 'message', level: 'warn', text });
    return text;
  };
  const refuse = (what, answer) => () => {
    const text = say(what);
    if (answer === undefined) throw new Error(text);
    return answer;
  };
  const closed = answers({ refuse,
    // The extension has the terminal already. It learns that it has ended.
    async terminal(alias, config) {
      const id = ++sequence, name = config?.name || 'Terminal';
      say('terminals');
      await ext.ExtHostTerminalService.$acceptTerminalOpened(id, alias, name, { name });
      await ext.ExtHostTerminalService.$acceptTerminalClosed(id, 1, ENDED);
    },
  });
  return {
    restricted,
    /** The service that extensions get. One that nobody has thought of stays closed. */
    service(name, service) {
      if (isOpen(name)) return service;
      const own = closed[name];
      return new Proxy({}, {
        get: (_, method) => typeof method !== 'string' ? undefined : own && Object.hasOwn(own, method) ? own[method] : nothing,
      });
    },
    isOpen,
    drops: type => restricted && DROPPED.has(type),
    /** A command of a part that is closed. */
    refuse: what => refuse(what)(),
  };
}
