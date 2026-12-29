// The extension host over there counts its handles from zero, as the first one
// here does. The workbench tells hosts apart by their handles, so these change
// on the way. The other hosts count from a number of their own.

// Where the handles are, by service and call. Without an entry it's the first
// argument, if that is a number.
const calls = {
  LanguageFeatures: {
    // The second one belongs to the event of a provider.
    $registerCodeLensSupport: [0, 2], $registerInlineValuesProvider: [0, 2], $registerDocumentSemanticTokensProvider: [0, 3],
    $registerDocumentRangeSemanticTokensProvider: [0, 3], $registerInlayHintsProvider: [0, 3], $registerFoldingRangeProvider: [0, 3],
  },
  SCM: { $registerSourceControl: [0, 1] },
  Workspace: { $startTextSearch: [3], $updateWorkspaceFolders: [] },
  // The second one belongs to the event of a provider here, too.
  Notebook: { $registerNotebookCellStatusBarItemProvider: [0, 1], $unregisterNotebookCellStatusBarItemProvider: [0, 1] },
  NotebookKernels: { $addKernelSourceActionProvider: [0, 1], $removeKernelSourceActionProvider: [0, 1] },
  // The other numbers are a process and a way to find ports.
  TunnelService: { $registerPortsAttributesProvider: [1], $setRemoteTunnelService: [], $setCandidatePortSource: [] },
  // The workbench counts who asks a provider for the look of a link.
  DataChannels: { $acceptLinkPresentationProviderData: [] },
  // The first one belongs to a running debugger, and the workbench counts those.
  DebugService: {
    $registerDebugConfigurationProvider: [5], $registerDebugAdapterDescriptorFactory: [1],
    $acceptDAMessage: [], $acceptDAError: [], $acceptDAExit: [],
  },
};
const plain = ['AgentEditorComments', 'Comments', 'Decorations', 'DocumentContentProviders', 'EditorInsets', 'FileSystem', 'LabelService',
  'Languages', 'Progress', 'QuickDiff', 'QuickOpen', 'Search', 'Share', 'Task', 'Urls'];
for (const name of plain) calls[name] = {};

const answers = {
  AgentEditorComments: {}, Comments: {}, Decorations: {}, DocumentContentProviders: {}, EditorInsets: {}, FileSystem: {}, LanguageFeatures: {},
  Notebook: { $releaseNotebookCellStatusBarItems: [1] }, NotebookKernels: {}, Progress: {}, QuickDiff: {}, SCM: {}, Search: {}, Share: {}, Task: {}, Urls: {},
  DataChannels: { $createLinkPresentationWatcher: [1], $disposeLinkPresentationWatcher: [] },
  // An item is known by its place in the list.
  QuickOpen: { $onItemSelected: [] },
  Workspace: { $handleTextSearchResult: [1], $onWillCreateEditSessionIdentity: [] },
  DebugService: { $startDASession: [], $sendDAMessage: [], $stopDASession: [], $getVisualizerTreeItemChildren: [1] },
};

/** Where a service of the protocol has handles in a call. */
export function places(service, method) {
  const table = service.startsWith('MainThread') ? calls[service.slice(10)] : answers[service.slice(7)];
  return table && (Object.hasOwn(table, method) ? table[method] : [0]);
}

// Things without an ID of the extension have a number as their name.
const names = {
  MainThreadStatusBar: { $setEntry: 0, $disposeEntry: 0 }, ExtHostStatusBar: { $provideTooltip: 0 },
  MainThreadDiagnostics: { $changeMany: 0, $clear: 0 },
  MainThreadTextEditors: { $registerTextEditorDecorationType: 1, $removeTextEditorDecorationType: 0, $trySetDecorations: 1, $trySetDecorationsFast: 1 },
};
// Calls with a list of them.
const several = { ExtHostTunnelService: { $providePortAttributes: 0 }, ExtHostDebugService: { $disposeDebugVisualizers: 0 } };
// Calls whose answer has things that the workbench asks for by their number.
const told = {
  ExtHostDebugService: ['$provideDebugVisualizers', '$getVisualizerTreeItem', '$getVisualizerTreeItemChildren', '$editVisualizerTreeItem'],
};
const numbered = /^((?:_generated_diagnostic_collection_name_#|TextEditorDecorationType)?)(\d+)$/;

/** Changes the handles of what the workbench gives to commands. */
function marshalled(value, move) {
  if (Array.isArray(value)) return value.map(item => marshalled(item, move));
  if (!value?.$mid) return value;
  const next = { ...value }, at = (item, name) => { if (Number.isInteger(item?.[name])) item[name] = move(item[name]); };
  // The one of a change is its place in the group.
  if (next.sourceControlHandle === undefined) at(next, 'handle');
  at(next, 'sourceControlHandle');
  at(next, 'commentControlHandle');
  if (next.thread) at(next.thread = { ...next.thread }, 'commentControlHandle');
  return next;
}

/** `first` is the number from which the workbench counts the handles of this host. */
export function createHandles(first) {
  function change(service, method, args, by) {
    const move = handle => handle + by;
    if (service === 'ExtHostCommands') return [args[0], ...args.slice(1).map(value => marshalled(value, move))];
    const name = names[service]?.[method], next = [...args];
    if (name !== undefined) next[name] = String(next[name]).replace(numbered, (_, kind, number) => kind + move(Number(number)));
    const list = several[service]?.[method];
    if (list !== undefined) next[list] = next[list].map(move);
    // A list of its own is known by its number too.
    if (method === '$createOrUpdate') next[0] = { ...next[0], id: move(next[0].id) };
    for (const i of places(service, method) ?? []) if (Number.isInteger(next[i])) next[i] = move(next[i]);
    return next;
  }
  return {
    /** The arguments of a call from there. */
    from: (service, method, args) => change(service, method, args, first),
    /** The arguments of a call to there. */
    to: (service, method, args) => change(service, method, args, -first),
    /** The answer to such a call, which is still on its way. */
    answer(service, method, reply) {
      if (!told[service]?.includes(method)) return reply;
      const move = item => Number.isInteger(item?.id) ? { ...item, id: item.id + first } : item;
      return reply.then(value => Array.isArray(value) ? value.map(move) : move(value));
    },
  };
}
