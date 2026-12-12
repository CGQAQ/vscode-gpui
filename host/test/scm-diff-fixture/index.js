const vscode = require('vscode');

exports.activate = context => {
  const root = vscode.workspace.workspaceFolders[0].uri;
  const file = vscode.Uri.joinPath(root, 'notes.txt');
  const repo = vscode.scm.createSourceControl('diff-fixture', 'Fixture SCM', root);
  const group = repo.createResourceGroup('changes', 'Pending');
  const reads = Object.create(null);
  const report = value => vscode.window.showInformationMessage(value);
  const command = (name, fn) => context.subscriptions.push(vscode.commands.registerCommand('compare.' + name, fn));
  context.subscriptions.push(repo, vscode.workspace.registerTextDocumentContentProvider('fixture-base', {
    provideTextDocumentContent(uri) {
      if (!uri.path.endsWith('/notes.txt')) throw new Error('Unexpected resource');
      if (uri.query === 'markers') return Array.from({ length: 24 }, (_, i) => 'Original line ' + (i + 1)).join('\n');
      return uri.query + ' content\n';
    },
  }));
  const version = query => ({
    label: query,
    provideOriginalResource(uri) {
      reads[query] = (reads[query] ?? 0) + 1;
      return uri.with({ scheme: 'fixture-base', query });
    },
  });
  repo.quickDiffProvider = version('Working Tree');
  repo.secondaryQuickDiffProvider = version('Staged');
  group.resourceStates = [{
    resourceUri: file, command: { title: 'Inspect', command: 'compare.inspect', arguments: [file] },
  }];
  const branch = { command: 'compare.branch', title: '$(git-branch) main', tooltip: 'Switch branch', arguments: [repo, file] };
  repo.statusBarCommands = [branch];
  command('markers', () => { repo.quickDiffProvider = version('markers'); });
  command('reads', () => report(JSON.stringify({ kind: 'reads', reads })));
  command('branch', (target, uri) => {
    if (target !== repo || uri !== file) throw new Error('Status command lost its original arguments');
    report('Branch for ' + target.label);
  });
  command('inspect', uri => report('Inspected ' + uri.path.split('/').pop()));
  command('replaceStatus', () => { repo.statusBarCommands = [{ ...branch, title: '$(git-branch) next' }]; });
  command('clearStatus', () => { repo.statusBarCommands = undefined; });
  command('noOriginal', () => { repo.quickDiffProvider = { provideOriginalResource: () => undefined }; });
  command('pending', () => {
    repo.quickDiffProvider = {
      label: 'Pending',
      provideOriginalResource(uri, token) {
        report('Looking up original');
        return new Promise(resolve => token.onCancellationRequested(() => {
          report('Lookup cancelled');
          resolve(uri.with({ scheme: 'fixture-base', query: 'Stale' }));
        }));
      },
    };
  });
  command('standalone', () => {
    const add = (language, label, folder = root) => vscode.window.registerQuickDiffProvider(
      { language, scheme: 'file' }, version(label), label, label, folder);
    const baseline = add('plaintext', 'Checkpoint');
    context.subscriptions.push(baseline, add('javascript', 'Wrong language'),
      add('plaintext', 'Wrong root', vscode.Uri.joinPath(root, 'subdirectory')));
    command('unregister', () => baseline.dispose());
    report('Registered');
  });
  command('disable', () => {
    repo.quickDiffProvider = undefined;
    repo.secondaryQuickDiffProvider = undefined;
  });
  command('dispose', () => repo.dispose());
};
