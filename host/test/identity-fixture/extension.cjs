const v = require('vscode');
const { workspace, Uri, EditSessionIdentityMatch } = v;
const say = value => v.window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const events = [];
  let mode = 'Partial', registrations;
  function block(token, stage) {
    return new Promise(resolve => {
      token.onCancellationRequested(() => { say('cancelled ' + stage); resolve(); });
      say('waiting ' + stage);
    });
  }
  function register() {
    registrations = v.Disposable.from(
      workspace.registerEditSessionIdentityProvider('file', {
        provideEditSessionIdentity(folder, token) {
          events.push('identify ' + folder.name);
          if (mode === 'identify') return block(token, mode);
          if (mode === 'missing') return;
          return 'private-id-' + folder.index;
        },
        provideEditSessionIdentityMatch(a, b, token) {
          events.push(a === 'private-id-1' && b === 'private-id-0' ? 'compare' : 'wrong order');
          if (mode === 'compare') return block(token, mode);
          return EditSessionIdentityMatch[mode];
        },
      }),
      workspace.registerCanonicalUriProvider('file', {
        async provideCanonicalUri(uri, { targetScheme }, token) {
          events.push(['canonical', uri.fsPath, targetScheme]);
          if (mode === 'canonical') await block(token, mode);
          if (mode === 'credentials') return Uri.parse('https://user:private-id-test@example.invalid/resource');
          if (mode === 'wrong') return Uri.parse('command:run');
          if (mode === 'missing') return;
          return Uri.from({ scheme: targetScheme, authority: 'example.invalid', path: '/some path' });
        },
      }),
    );
    context.subscriptions.push(registrations);
  }
  register();
  context.subscriptions.push(workspace.onWillCreateEditSessionIdentity(event => {
    events.push('will ' + event.workspaceFolder.name);
    event.waitUntil(mode === 'will' ? block(event.token, mode) : new Promise(resolve => {
      setImmediate(() => { events.push('prepared ' + event.workspaceFolder.name); resolve(); });
    }));
  }));
  context.subscriptions.push(v.commands.registerCommand('test.identity', async (op, value) => {
    if (op === 'events') return say(events.splice(0));
    if (op === 'dispose') registrations.dispose();
    if (op === 'register') register();
    if (op === 'mode') mode = value;
    if (op === 'external') {
      const result = await workspace.getCanonicalUri(workspace.workspaceFolders[0].uri,
        { targetScheme: 'https' }, new v.CancellationTokenSource().token);
      return say(result?.toString() ?? null);
    }
    if (op === 'command') {
      // A caller cannot inject a resource or retrieve the resulting URI.
      const result = await v.commands.executeCommand(value, Uri.file('/outside'), 'command');
      return say(result ?? null);
    }
    return say('done');
  }));
};
