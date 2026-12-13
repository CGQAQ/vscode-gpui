const { window, workspace, env, Uri, commands, ExternalUriOpenerPriority: Priority } = require('vscode');
const message = value => { window.showInformationMessage(JSON.stringify(value)); };
function wait(token) {
  message('pending');
  return new Promise(resolve => token.onCancellationRequested(() => { message('canceled'); resolve('stale'); }));
}
exports.activate = () => {
  commands.registerCommand('fixture.register', () => {
    const link = window.registerShareProvider({ scheme: 'file', language: 'javascript' }, {
      id: 'link', label: 'Create link', priority: 20,
      provideShare: ({ resourceUri, selection }) => {
        message([resourceUri.toString(), selection?.start.character, selection?.end.character]);
        return Uri.parse('https://example.org/share');
      },
    });
    const text = window.registerShareProvider({ scheme: 'file' }, {
      id: 'text', label: 'Copy text', priority: 5,
      provideShare: ({ resourceUri, selection }, token) => selection?.start.character === 2
        ? wait(token) : 'command:do-not-run/' + resourceUri.path,
    });
    commands.registerCommand('fixture.remove', () => { link.dispose(); text.dispose(); });
    commands.registerCommand('fixture.share', () => commands.executeCommand('workbench.action.share'));
    message('registered');
  });
  workspace.registerTextDocumentContentProvider('preview', { provideTextDocumentContent: () => 'Preview text' });
  const opener = (id, schemes) => window.registerExternalUriOpener(id, {
    canOpenExternalUri(uri, token) {
      if (id === 'secondary') return uri.path === '/tie' ? Priority.Default : Priority.Option;
      switch (uri.path) {
        case '/none': return Priority.None;
        case '/wait': return wait(token);
        case '/tie': return Priority.Default;
        case '/target': return { priority: Priority.Preferred, targetUri: Uri.parse('preview:/test') };
        case '/unsafe': return { priority: Priority.Preferred, targetUri: Uri.parse('command:fixture.register') };
        default: return Priority.Preferred;
      }
    },
    openExternalUri(uri, context, token) {
      if (uri.path === '/wait-open') return wait(token);
      message({ id, href: uri.toString(true), source: context.sourceUri.toString(true), column: context.viewColumn });
    },
  }, { schemes, label: 'Open ' + id });
  const main = opener('main', ['https', 'http']);
  opener('secondary', ['https']);
  commands.registerCommand('fixture.dispose', () => main.dispose());
  commands.registerCommand('fixture.external', async (href, allowContributedOpeners, openToSide) => {
    message(await env.openExternal(Uri.parse(href), { allowContributedOpeners, openToSide }));
  });
};
