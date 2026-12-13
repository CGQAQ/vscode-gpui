const { commands, window, workspace, env, Uri, EventEmitter, FileType } = require('vscode');

exports.activate = async context => {
  const register = (id, run) => context.subscriptions.push(commands.registerCommand(id, run));
  const execute = commands.executeCommand;
  register('test.openSidebar', () => execute('workbench.view.extension.test-sidebar'));
  register('test.sidebarHistory', () => window.showInformationMessage('Session history requested'));
  register('test.sidebarAction', () => window.showInformationMessage('New session requested'));
  let activeView;
  register('test.setViewBadge', (value, tooltip, description, title) => {
    if (!activeView) return;
    activeView.description = description ?? undefined;
    activeView.badge = value == null ? undefined : { value, tooltip };
    if (title !== undefined) activeView.title = title ?? undefined;
  });
  register('test.hideSidebar', (key, value) => execute('setContext', key, value));
  register('test.external', async url => window.showInformationMessage(JSON.stringify(await env.openExternal(Uri.parse(url)))));
  register('test.resources', async () => {
    const log = window.createOutputChannel('Sidebar', { log: true });
    const files = new EventEmitter();
    const content = Uri.parse('fixture-doc:/example');
    const virtual = Uri.parse('fixture-fs:/example');
    context.subscriptions.push(log, files, window.registerUriHandler({ handleUri() {} }),
      workspace.registerTextDocumentContentProvider(content.scheme, {
        provideTextDocumentContent: () => 'extension document',
      }),
      workspace.registerFileSystemProvider(virtual.scheme, {
        onDidChangeFile: files.event, watch() {}, stat: () => ({ type: FileType.File, ctime: 0, mtime: 0, size: 5 }),
        readFile: () => Buffer.from('bytes'), readDirectory: () => [], writeFile() {}, createDirectory() {}, delete() {}, rename() {},
      }, { isReadonly: true }));
    log.info('Providers registered');
    const doc = await workspace.openTextDocument(content);
    const file = await workspace.openTextDocument(virtual);
    const links = await execute('vscode.executeLinkProvider', window.activeTextEditor.document.uri);
    window.showInformationMessage(JSON.stringify([doc.getText(), file.getText(), links.map(link => link.target.scheme)]));
  });
  register('test.liveTabs', async action => {
    const group = window.tabGroups.activeTabGroup;
    if (action === 'closeActive') {
      const closed = !!group.activeTab && await window.tabGroups.close(group.activeTab);
      return window.showInformationMessage('Tab closed ' + closed);
    }
    const tabs = group.tabs.map(tab => [tab.label, tab.isActive, tab.isDirty]);
    return window.showInformationMessage('Live tabs ' + JSON.stringify(tabs));
  });
  register('test.groups', () => window.showInformationMessage(JSON.stringify(
    window.tabGroups.all.map(group => [group.isActive, group.viewColumn, group.activeTab?.label]),
  )));
  const registration = window.registerWebviewViewProvider('test.secondary', {
    resolveWebviewView(view) {
      activeView = view;
      view.onDidDispose(() => { activeView = undefined; });
      view.description = 'Workspace';
      view.badge = { value: 3, tooltip: '3 pending items' };
      view.webview.options = { enableScripts: true };
      view.webview.onDidReceiveMessage(async message => {
        if (message.type === 'binary' && message.data instanceof Uint8Array) {
          message.data.reverse();
          await view.webview.postMessage({ data: message.data, raw: message.data.buffer });
        }
        if (message.type === 'ping') {
          await view.webview.postMessage({ type: 'pong' });
          window.showInformationMessage('Secondary view connected');
        }
      });
      view.onDidChangeVisibility(() => window.showInformationMessage('Secondary visible ' + view.visible));
      view.webview.html = `<!doctype html>
        <p id="label">Secondary view ready</p>
        <script>
          const api = acquireVsCodeApi();
          window.addEventListener('message', event => {
            if (event.data.type === 'pong') document.querySelector('#label').textContent = 'Secondary view connected';
          });
          api.postMessage({ type: 'ping' });
        </script>`;
    },
  }, { webviewOptions: { retainContextWhenHidden: true } });
  context.subscriptions.push(registration);
  register('test.showSecondary', preserveFocus => activeView.show(preserveFocus));
  register('test.replaceSecondary', () => {
    registration.dispose();
    context.subscriptions.push(window.registerWebviewViewProvider('test.secondary', {
      resolveWebviewView(view) {
        view.show(true);
        view.webview.html = '<p>Replacement</p>';
      },
    }));
    window.showInformationMessage('Replaced');
  });
  await execute('setContext', 'test.registered', true);
};
