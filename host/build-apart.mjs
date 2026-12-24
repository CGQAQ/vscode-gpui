// Several extension hosts share one workbench. Each counts its handles from a
// number of its own, so a handle alone tells which host it belongs to.
import { readFileSync } from 'node:fs';
import { basename, resolve } from 'node:path';

const role = JSON.stringify(resolve(import.meta.dirname, 'src/apart/role.mjs'));

// What crosses to the workbench: the names of the counters in each file.
const counters = {
  'cache.ts': ['_idPool = 1'],
  'extHostAiRelatedInformation.ts': ['_nextHandle = 0'],
  'extHostAiSettingsSearch.ts': ['_nextHandle = 0'],
  'extHostCodeInsets.ts': ['_handlePool = 0'],
  'extHostComments.ts': ['handlePool = 0', '_handlePool: number = 0'],
  'extHostDataChannels.ts': ['_linkPresentationWatcherHandlePool = 0', '_linkPresentationProviderHandlePool = 0'],
  'extHostDebugService.ts': ['_debugVisualizationTreeItemIdsCounter = 0', '_visualizerIdCounter = 0',
    '_configProviderHandleCounter = 0', '_adapterFactoryHandleCounter = 0'],
  'extHostDecorations.ts': ['_handlePool = 0'],
  'extHostDiagnostics.ts': ['_idPool: number = 0'],
  'extHostDocumentContentProviders.ts': ['_handlePool = 0'],
  'extHostEmbedding.ts': ['_handlePool: number = 0'],
  'extHostEmbeddingVector.ts': ['_nextHandle = 0'],
  'extHostFileSystem.ts': ['_handlePool: number = 0'],
  'extHostGitExtensionService.ts': ['_handlePool: number = 0'],
  'extHostLabelService.ts': ['_handlePool: number = 0'],
  'extHostLanguageFeatures.ts': ['_handlePool: number = 0'],
  'extHostLanguageModels.ts': ['_idPool = 1'],
  'extHostLanguages.ts': ['_handlePool: number = 0'],
  'extHostManagedSockets.ts': ['_remoteSocketIdCounter = 0'],
  'extHostNotebook.ts': ['_notebookStatusBarItemProviderHandlePool: number = 0', 'private _handlePool = 0'],
  'extHostNotebookKernels.ts': ['_kernelDetectionTaskHandlePool: number = 0', '_kernelSourceActionProviderHandlePool: number = 0',
    'private _handlePool: number = 0', 'static HANDLE = 0'],
  'extHostProgress.ts': ['_handles: number = 0'],
  'extHostQuickDiff.ts': ['handlePool: number = 0'],
  'extHostQuickOpen.ts': ['_nextId = 1', '_instances = 0'],
  'extHostSCM.ts': ['_handlePool: number = 0'],
  'extHostSearch.ts': ['_handlePool = 0'],
  'extHostShare.ts': ['handlePool: number = 0'],
  'extHostSpeech.ts': ['ID_POOL = 1'],
  'extHostStatusBar.ts': ['ID_GEN = 0'],
  'extHostTask.ts': ['_handleCounter = 0'],
  'extHostTerminalService.ts': ['nextLinkId = 1'],
  'extHostTesting.ts': ['followupCounter = 0'],
  'extHostTunnelService.ts': ['_providerHandleCounter: number = 0'],
  'extHostUrls.ts': ['HandlePool = 0'],
  'extHostWorkspace.ts': ['_providerHandlePool = 0'],
};
const others = {
  // The workbench only knows the keys of decorations, and the numbers of searches.
  'extHostTextEditor.ts': [["new IdGenerator('TextEditorDecorationType')", "new IdGenerator('TextEditorDecorationType' + (FIRST || ''))"]],
  'extHostWorkspace.ts': [['this._requestIdProvider = new Counter();', 'this._requestIdProvider = new Counter();\n' +
    'if (FIRST) this._requestIdProvider.getNext = () => FIRST + Counter.prototype.getNext.call(this._requestIdProvider);']],
};
const files = /[\\/]workbench[\\/]api[\\/]common[\\/]\w+\.ts$/;

export function count(path, source) {
  const name = basename(path), starts = counters[name] ?? [], edits = others[name] ?? [];
  if (!starts.length && !edits.length) return source;
  for (const start of starts) {
    if (!source.includes(start + ';')) throw new Error('Review the handles of ' + name + ': ' + start);
    source = source.replaceAll(start + ';', start.replace(/= (\d)$/, '= FIRST + $1;'));
  }
  for (const [before, after] of edits) {
    if (source.split(before).length !== 2) throw new Error('Review the handles of ' + name + ': ' + before);
    source = source.replace(before, () => after);
  }
  return 'import { FIRST } from ' + role + ';\n' + source;
}

/** Counts in the files that other adapters load, and then in the remaining ones. */
export function countApart(build) {
  const context = Object.create(build);
  const taken = [];
  context.onLoad = (options, load) => {
    taken.push(options.filter);
    build.onLoad(options, async args => {
      const result = await load(args);
      return result?.contents && files.test(args.path) ? { ...result, contents: count(args.path, result.contents) } : result;
    });
  };
  build.onLoad({ filter: files }, ({ path }) => {
    if (taken.some(filter => filter.test(path)) || !counters[basename(path)] && !others[basename(path)]) return;
    return { loader: 'ts', contents: count(path, readFileSync(path, 'utf8')) };
  });
  return context;
}
