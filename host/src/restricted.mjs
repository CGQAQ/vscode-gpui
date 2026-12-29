// Extensions in a window that the user does not trust. Only what an extension
// says about itself lets it run there. The workbench doesn't start anything
// for it: no tasks, debuggers, terminals, tests or notebooks.

const LEVELS = [true, false, 'limited'];
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const isPlace = value => typeof value?.uri === 'string' && typeof value.name === 'string';

/**
 * How this window treats extensions. The app sets the variable for a folder
 * that is not trusted. What can't be read must never count as trusted.
 */
export function readMode(text) {
  if (text === undefined) return { restricted: false, trusted: true };
  const { support, inside, remote, granted = false, kinds = {}, far, folder, folders, layout, wishes = {} } = JSON.parse(text);
  if (!isObject(support) || !Array.isArray(inside) || !inside.every(Number.isSafeInteger) || !['string', 'undefined'].includes(typeof remote) || typeof granted !== 'boolean'
    || (layout !== undefined && !(remote !== undefined && Array.isArray(layout?.folders) && layout.folders.every(isPlace) && ['string', 'undefined'].includes(typeof layout.file)))
    || !isObject(kinds) || !isObject(wishes) || (folder !== undefined && !isPlace(folder)) || (folders !== undefined && !(remote === undefined && Array.isArray(folders) && folders.every(isPlace))) || (far !== undefined && !(remote !== undefined && Number.isSafeInteger(far?.first) && Array.isArray(far.extensions)))) {
    throw new Error('Expected how extensions run in Restricted Mode');
  }
  // `restricted` stays when the user trusts the folder. Then only a new host opens the rest.
  // Trust in a folder of another computer allows nothing here, so it has a name of its own.
  // The other computer has the `folder`, or a `layout` with several of them and maybe a workspace file.
  // `far` has the extensions over there. The roots from `first` on are their copies.
  // Extensions provide `folders`. There, too, trust allows nothing on this computer.
  // The user can know better which others work there: `wishes`.
  return { restricted: true, trusted: false, support, inside, remote, granted, kinds, far, folder, folders, layout, wishes };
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

/** Whether an extension can work in a folder that is on no disk: `true`, `false` or `'limited'`. */
export function supportsProvided(manifest, wishes = {}) {
  const id = `${manifest.publisher}.${manifest.name}`.toLowerCase();
  const wish = Object.entries(wishes).findLast(([key]) => key.toLowerCase() === id)?.[1];
  if (typeof wish === 'boolean') return wish;
  const declared = manifest.capabilities?.virtualWorkspaces;
  if (typeof declared === 'boolean') return declared;
  return LEVELS.includes(declared?.supported) ? declared.supported : true;
}

/**
 * What Restricted Mode does with each of these extensions, by ID. `off` says
 * why one doesn't run, and `by` which other one it waits for. An extension
 * that isn't in the result runs as always.
 */
export function restrict(items, { restricted, support, inside, folders, granted, wishes }) {
  const found = new Map();
  if (!restricted) return found;
  const idOf = item => item.info.id.toLowerCase();
  for (const item of items) {
    const { description, label } = item;
    if (folders && supportsProvided(description, wishes) === false) {
      const why = description.capabilities?.virtualWorkspaces?.description;
      found.set(idOf(item), { off: 'virtual', text: typeof why === 'string' ? label(why).slice(0, 1000) : undefined });
      continue;
    }
    if (granted) continue;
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

// `TerminalExitReason.Process`
const ENDED = 2;
const nothing = () => {};
const list = () => [];

// The services that extensions keep. What they show or change belongs to the
// editor. Those that care about trust ask for it themselves.
const OPEN = new Set([
  'AgentEditorComments', 'AiEmbeddingVector', 'AiRelatedInformation', 'AiSettingsSearch', 'Authentication', 'BulkEdits',
  'Clipboard', 'Commands', 'Comments', 'Configuration', 'Console', 'CustomEditors', 'DataChannels', 'Decorations', 'Diagnostics', 'Dialogs',
  'DocumentContentProviders', 'DocumentDiff', 'Documents', 'DownloadService', 'EditorInsets', 'EditorTabs', 'Embeddings',
  'Errors', 'ExtensionService', 'FileSystem', 'FileSystemEventService', 'LabelService', 'LanguageFeatures',
  'LanguageModelTools', 'LanguageModels', 'Languages', 'Localization', 'Logger', 'MessageService', 'OutputService', 'Power',
  'ProfileContentHandlers', 'Progress', 'QuickDiff', 'QuickOpen', 'SCM', 'Search', 'SecretState', 'Share', 'Speech',
  'StatusBar', 'Storage', 'Telemetry', 'TextEditors', 'Timeline', 'TreeViews', 'UriOpeners', 'Urls', 'WebviewPanels',
  'WebviewViews', 'Webviews', 'Window', 'Workspace',
].map(name => 'MainThread' + name));

// Extensions of another computer run in a host that comes with VS Code's
// server. These services need to know which extension asks, and that host
// doesn't say so.
const UNNAMED = ['AiEmbeddingVector', 'AiRelatedInformation', 'AiSettingsSearch', 'Embeddings', 'LanguageModelTools', 'LanguageModels', 'Speech'];
/** The services for extensions that run on another computer. */
export const OPEN_THERE = new Set([...OPEN].filter(name => !UNNAMED.includes(name.slice(10))));

// Open for all extensions once the user trusts a folder of another computer.
// The window starts these programs there.
const PROGRAMS = new Set(['MainThreadDebugService', 'MainThreadTask', 'MainThreadTerminalService', 'MainThreadTerminalShellIntegration',
  'MainThreadTesting', 'MainThreadTunnelService']);
const PARTS = ['debug', 'ports', 'tasks', 'terminals', 'tests'], MESSAGES = ['task', 'cancelInput', 'debug', 'terminal', 'testing'];
// Open for the folder of an extension if the user trusts it. Everything there
// is what extensions do themselves, so no shell can start.
const OWN = new Set(['MainThreadDebugService', 'MainThreadTask', 'MainThreadTesting']), OWN_PARTS = ['debug', 'tasks', 'tests'];
const TERMINALS = 'MainThreadTerminalService';
// Notebooks also open in the folder of an extension, if the user trusts it.
const NOTEBOOKS = new Set(['Notebook', 'NotebookDocuments', 'NotebookEditors', 'NotebookKernels', 'NotebookRenderers'].map(name => 'MainThread' + name));
const BOOK_MESSAGES = ['notebook', 'notebookToolbarCommand', 'notebookCellCommand', 'readNotebooks'];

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
  // Only for extensions on another computer.
  MainThreadAiRelatedInformation: { $getAiRelatedInformation: list },
  MainThreadEmbeddings: { $computeEmbeddings: refuse('models') },
  MainThreadLanguageModelTools: { $getTools: list, $invokeTool: refuse('models'), $countTokensForInvocation: refuse('models') },
  MainThreadLanguageModels: {
    $selectChatModels: list, $tryStartChatRequest: refuse('models'), $countTokens: refuse('models'), $fileIsIgnored: () => false,
  },
});

const TEXTS = {
  tasks: "Extensions can't run tasks in Restricted Mode.",
  debug: "Extensions can't start debugging in Restricted Mode.",
  terminals: "Extensions can't open terminals in Restricted Mode.",
  tests: "Extensions can't run tests in Restricted Mode.",
  notebooks: "Extensions can't open notebooks in Restricted Mode.",
  browser: "Extensions can't open browser tabs in Restricted Mode.",
  ports: "Extensions can't forward ports in Restricted Mode.",
  models: "Extensions can't use language models in Restricted Mode.",
};
const NO_SHELL = "Extensions can't start a shell in a virtual folder yet.";
const THERE = ' in a folder of another computer yet.', PROVIDED = ' in a virtual folder yet.';
const LATER = ' You trust this folder now, so restart the extensions first.';

// What the workbench tells the parts that are closed.
const DROPPED = new Set([
  'task', 'cancelInput', 'debug', 'testing', 'terminal', 'notebook', 'notebookToolbarCommand', 'notebookCellCommand',
  'readNotebooks', 'browserTabs', 'browserTools',
]);
const GIT = new Set(['gitUpdated', 'gitOutput', 'gitMessage', 'gitAsk']);

/** Keeps the closed parts closed as long as this host runs, even if the user trusts the folder meanwhile. `git` says whether Git runs on the computer that has it. */
export function createGate(mode, { ext, send, git }) {
  const { restricted } = mode;
  // Trust that comes later needs a new host.
  const starts = mode.remote !== undefined && mode.granted, books = mode.granted, owns = mode.folders !== undefined && mode.granted;
  // In a remote window, only the extension that finds the computer runs. It
  // may carry the connection itself.
  const isOpen = name => !restricted || OPEN.has(name) || (starts && PROGRAMS.has(name)) || (owns && OWN.has(name)) || (books && NOTEBOOKS.has(name)) || (mode.remote !== undefined && name === 'MainThreadManagedSockets');
  // The terminals that open have small numbers.
  let sequence = 1e9;
  const say = what => {
    // Trust opens these also for the folder of an extension.
    const opens = what === 'notebooks' || mode.folders !== undefined && OWN_PARTS.includes(what);
    const place = !opens && (mode.remote === undefined ? mode.folders && PROVIDED : !PARTS.includes(what) && THERE);
    const known = owns && what === 'terminals' ? NO_SHELL : place ? TEXTS[what].replace(' in Restricted Mode.', place) : TEXTS[what];
    const text = known + (mode.trusted || opens && mode.granted ? LATER : '');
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
  // One that nobody has thought of stays closed.
  const shut = own => new Proxy({}, {
    get: (_, method) => typeof method !== 'string' ? undefined : own && Object.hasOwn(own, method) ? own[method] : nothing,
  });
  // A terminal that an extension writes itself starts nothing.
  const written = service => new Proxy(service, {
    get: (all, method) => method !== '$createTerminal' ? all[method]
      : (alias, config) => (config?.isExtensionCustomPtyTerminal ? all : closed[TERMINALS]).$createTerminal(alias, config),
  });
  return {
    restricted,
    /** The service that extensions get. */
    service: (name, service) => isOpen(name) ? service : owns && name === TERMINALS ? written(service) : shut(closed[name]),
    /** The same for those that run on another computer. */
    there: (name, service) => OPEN_THERE.has(name) || (starts && (PROGRAMS.has(name) || NOTEBOOKS.has(name))) ? service : shut(closed[name]),
    isOpen,
    drops(type) {
      if (!restricted) return false;
      // Editors of extensions keep their changes wherever the user trusts the folder.
      if (type === 'customRecovery') return !mode.granted;
      return DROPPED.has(type) && !((starts || owns) && MESSAGES.includes(type)) && !(books && BOOK_MESSAGES.includes(type)) || !git && GIT.has(type);
    },
    /** Whether the commands of a part are closed. */
    closes: what => restricted && !(what === 'notebooks' ? books : starts && PARTS.includes(what) || owns && OWN_PARTS.includes(what)),
    /** A command of a part that is closed. */
    refuse: what => refuse(what)(),
  };
}
