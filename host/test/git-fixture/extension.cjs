const vscode = require('vscode');

exports.activate = async context => {
  const ext = vscode.extensions.getExtension('vscode.git');
  const api = ext && (await ext.activate()).getAPI(1);
  let changes = 0, opened = 0, closed = 0, original, listener;
  const command = (id, action) => context.subscriptions.push(
    vscode.commands.registerCommand('fixture.git.' + id, async () => {
      const value = await action();
      vscode.window.showInformationMessage(JSON.stringify(value));
    }));
  if (api) {
    // Wait for discovery to finish before counting subsequent changes.
    if (api.state === 'uninitialized') await api.openRepository(vscode.workspace.workspaceFolders[0].uri);
    context.subscriptions.push(
      api.onDidOpenRepository(() => opened++),
      api.onDidCloseRepository(() => closed++),
    );
  }
  command('inspect', async () => {
    if (!api) return null;
    const uri = vscode.workspace.workspaceFolders[0].uri;
    const repo = await api.openRepository(uri);
    if (repo && !original) {
      original = repo;
      listener = repo.state.onDidChange(() => changes++);
      context.subscriptions.push(listener);
    }
    const state = repo?.state;
    const paths = key => state?.[key].map(item => [item.uri.fsPath, item.status]);
    return {
      name: ext.packageJSON.displayName, readOnly: api.codeGPUIReadOnly, changes, opened, closed,
      branch: state?.HEAD?.name, commit: state?.HEAD?.commit,
      roots: api.repositories.map(r => r.rootUri.fsPath),
      same: repo === original, lookup: api.getRepository(vscode.Uri.joinPath(uri, 'test.js')) === repo,
      staged: paths('indexChanges'), work: paths('workingTreeChanges'), untracked: paths('untrackedChanges'),
      merge: paths('mergeChanges'), upstream: state?.HEAD?.upstream, apart: state?.HEAD?.upstream && [state.HEAD.behind, state.HEAD.ahead],
      remotes: state?.remotes?.length ? state.remotes : undefined,
    };
  });
  command('refresh', async () => {
    try { await original.status(); return 'refreshed'; }
    catch (error) { return error.message; }
  });
  command('dispose', () => { listener.dispose(); return changes; });
};
