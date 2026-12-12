const { commands, window, Uri } = require('vscode');
exports.activate = context => {
  const register = (name, fn) => context.subscriptions.push(commands.registerCommand('menus.' + name, fn));
  const set = (key, value) => commands.executeCommand('setContext', 'menus.' + key, value);
  const show = value => window.showInformationMessage(JSON.stringify(value));
  register('enable', async () => {
    await set('languages', ['plaintext']);
    await set('ready', true);
    return show('menus enabled');
  });
  register('clear', async () => {
    await set('ready', undefined);
    return show('menus cleared');
  });
  register('inspect', resource => show(Uri.isUri(resource) ? resource.fsPath : 'no resource'));
  register('tab', (resource, tab) => show({
    uri: Uri.isUri(resource) ? (resource.scheme === 'file' ? resource.fsPath : resource.toString()) : null,
    group: tab?.groupId, slot: tab?.editorIndex,
    active: window.activeTextEditor?.document.uri.fsPath,
  }));
  register('action', options => {
    const editor = window.activeTextEditor;
    return show([options?.mode ?? 'palette', editor.document.getText(editor.selection)]);
  });
};
