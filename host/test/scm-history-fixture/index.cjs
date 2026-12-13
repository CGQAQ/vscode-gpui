const v = require('vscode');

exports.activate = context => {
  const root = v.workspace.workspaceFolders[0].uri;
  const repo = v.scm.createSourceControl('history-test', 'History Test', root);
  repo.inputBox.visible = false;
  const message = text => v.window.showInformationMessage(text);
  const command = (id, handler) => context.subscriptions.push(v.commands.registerCommand('history.' + id, handler));
  const refs = new v.EventEmitter(), current = new v.EventEmitter(), artifacts = new v.EventEmitter();
  context.subscriptions.push(repo, refs, current, artifacts,
    v.workspace.registerTextDocumentContentProvider('history-test', {
      provideTextDocumentContent(uri) { return uri.query + ' notes'; },
    }));
  const uri = (file, query) => v.Uri.from({ scheme: 'history-test', path: '/' + file, query });
  const main = { id: 'refs/heads/main', name: 'main', revision: 'head', category: 'Branch' };
  const remote = { id: 'refs/remotes/origin/main', name: 'origin/main', revision: 'remote' };
  const other = { id: 'refs/heads/other', name: 'other', revision: 'branch' };
  const head = { id: 'head', displayId: 'cafe', subject: 'Improve notes', message: 'Improve notes', author: 'Ada', parentIds: ['parent'] };
  let build = 42, slow = false, blockRefs = false, release;
  repo.historyProvider = {
    currentHistoryItemRef: main, currentHistoryItemRemoteRef: remote,
    onDidChangeCurrentHistoryItemRefs: current.event, onDidChangeHistoryItemRefs: refs.event,
    async provideHistoryItemRefs() {
      if (blockRefs) {
        blockRefs = false;
        message('Loading refs');
        await new Promise(resolve => { release = resolve; });
      }
      return [other, main];
    },
    provideHistoryItems({ historyItemRefs: [revision], skip, limit }) {
      if (revision === 'branch') return skip === 0
        ? Array.from({ length: limit }, (_, i) => ({ ...head, subject: 'Change ' + i }))
        : [{ ...head, subject: 'Change ' + skip }];
      return revision === 'head' ? [head] : [];
    },
    resolveHistoryItem(id) { return id === 'head' ? { ...head, subject: 'Resolved notes', parentIds: ['base', 'merge'] } : undefined; },
    resolveHistoryItemRefsCommonAncestor(names) { return names.join(',') === 'main,origin/main' ? 'ancestor' : undefined; },
    provideHistoryItemChanges(id, parent) {
      if (parent === 'ancestor') return [{ uri: uri(id + '.txt', 'branch') }];
      if (parent === 'merge') return [{ uri: uri('merged.txt', 'merge') }];
      if (id !== head.id || parent !== 'base') return [];
      return [
        { uri: v.Uri.joinPath(root, 'notes.txt'), originalUri: uri('notes.txt', 'old'), modifiedUri: uri('notes.txt', 'new') },
        { uri: v.Uri.joinPath(root, 'deleted.txt'), originalUri: uri('deleted.txt', 'deleted') },
        { uri: v.Uri.joinPath(root, 'added.txt'), modifiedUri: uri('added.txt', 'added') },
      ];
    },
  };
  current.fire();
  const privateValue = { id: 'private-payload' };
  const provider = {
    onDidChangeArtifacts: artifacts.event,
    provideArtifactGroups() { return [{ id: 'build', name: 'Builds', supportsFolders: true }]; },
    async provideArtifacts(group, token) {
      if (group !== 'build') return [];
      if (slow) {
        slow = false;
        message('Loading artifacts');
        await new Promise(resolve => token.onCancellationRequested(() => {
          message('Cancelled artifacts');
          resolve();
        }));
      }
      return [
        { id: 'build-' + build, name: 'Build ' + build, description: 'Complete',
          command: { command: 'history.build', title: 'Open' } },
        { id: 'nested', name: 'release/artifact', command: { command: 'history.artifact', title: 'Inspect', arguments: [privateValue] } },
      ];
    },
  };
  repo.artifactProvider = provider;
  command('build', (source, artifact) => message(source === repo ? 'Opened ' + artifact.name : 'Invalid repository'));
  command('artifact', value => message(value === privateValue ? 'Original arguments' : 'Invalid arguments'));
  command('blockRefs', () => { blockRefs = true; message('Ready'); });
  command('release', () => { release(); message('Released'); });
  command('changeRef', () => refs.fire({ silent: false, added: [{ id: 'v1', name: 'v1' }],
    modified: [{ ...main, description: 'Updated' }], removed: [other] }));
  command('switchRef', () => { repo.historyProvider.currentHistoryItemRef = other; current.fire(); });
  command('changeBuild', () => { build++; artifacts.fire(['build']); });
  command('slow', () => { slow = true; message('Ready'); });
  command('replace', () => { repo.artifactProvider = provider; });
  command('disable', () => { repo.historyProvider = undefined; repo.artifactProvider = undefined; });
  command('dispose', () => repo.dispose());
};
