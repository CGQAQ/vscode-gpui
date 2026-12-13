const v = require('vscode');

exports.activate = context => {
  const report = value => v.window.showInformationMessage(JSON.stringify(value));
  let registration, mode, cancelled = 0;
  const calls = [];
  function register(name) {
    registration = v.workspace.registerAITextSearchProvider('file', {
      name,
      async provideAITextSearchResults(query, options, progress, token) {
        const [{ folder, followSymlinks }] = options.folderOptions;
        calls.push({ query, name, folder: folder.fsPath, count: options.folderOptions.length,
          max: options.maxResults, followSymlinks });
        if (mode === 'error') throw new Error('private-provider ' + query);
        if (mode === 'empty') return;
        if (mode === 'wait') {
          report('started');
          await new Promise(resolve => token.onCancellationRequested(resolve));
          cancelled++;
          progress.report(new v.AISearchKeyword('late result'));
          report('cancelled');
          return;
        }
        const keyword = new v.AISearchKeyword('queue');
        progress.report(keyword);
        progress.report(keyword);
        progress.report(new v.AISearchKeyword('misleading\nkeyword'));
        const range = new v.Range(0, 1, 0, 4);
        const match = uri => progress.report(new v.TextSearchMatch2(uri,
          [{ sourceRange: range, previewRange: range }], 'source'));
        const file = v.Uri.joinPath(folder, 'test.js');
        match(file);
        match(file.with({ query: 'untrusted' }));
        for (const path of ['../outside.js', 'excluded.js', 'node_modules/dep.js', 'link/outside.js']) {
          match(v.Uri.joinPath(folder, path));
        }
        return { limitHit: true };
      },
    });
    context.subscriptions.push(registration);
  }
  register('Local Index');
  context.subscriptions.push(v.commands.registerCommand('semantic.control', async op => {
    if (op === 'calls') return report({ calls, cancelled });
    if (op === 'ordinary') {
      const results = [];
      await v.workspace.findTextInFiles({ pattern: 'source' }, { include: '**/test.js' }, match => results.push(match.uri.fsPath));
      return report({ results, calls });
    }
    if (op === 'dispose' || op === 'replace') {
      registration.dispose();
      if (op === 'replace') register('Replacement');
    } else mode = op;
    report('done');
  }));
};
