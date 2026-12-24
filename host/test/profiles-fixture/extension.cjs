const { commands, window, workspace, Uri } = require('vscode');
const message = value => { window.showInformationMessage(JSON.stringify(value)); };
const wait = token => new Promise(resolve => {
  message('waiting');
  token.onCancellationRequested(() => { message('canceled'); resolve(null); });
});

const shortcuts = JSON.stringify({ name: 'Shortcuts', keybindings: JSON.stringify({
  platform: { darwin: 1, linux: 2, win32: 3 }[process.platform],
  keybindings: JSON.stringify([
    { key: 'ctrl+k ctrl+g', command: 'editor.action.toggleWordWrap', when: 'editorTextFocus' },
    { key: 'ctrl+k ctrl+q', command: 'demo.unavailable', when: 'demo.unknownContext &&' },
  ]),
}) });

exports.activate = async ({ globalState, workspaceState, subscriptions }) => {
  if (!globalState.keys().length) {
    globalState.setKeysForSync(['theme', 'count', 'theme', 'secret', 'accessToken', 'blob', 'note', 'flag']);
    await Promise.all([
      globalState.update('theme', 'dark'), globalState.update('count', 3),
      globalState.update('secret', 'dark'), globalState.update('accessToken', true),
      globalState.update('blob', { nested: 'private' }), globalState.update('note', 'do not share'),
      globalState.update('unregistered', true), workspaceState.update('flag', true),
    ]);
  }
  const handler = window.registerProfileContentHandler('fixture', {
    name: 'Test Profiles', description: 'Save or read a profile',
    async saveProfile(name, content, token) {
      if (process.env.TEST_PROFILE_DELAY) return wait(token);
      message({ name, content });
      return { id: 'exported', link: Uri.parse('command:neverRun') };
    },
    async readProfile(ref, token) {
      if (ref === 'wait') return wait(token);
      if (ref === 'missing') return null;
      if (ref === 'shortcuts') return shortcuts;
      if (ref === 'malformed') return '{"name":"sensitive-data';
      message({ ref: ref.toString(), uri: ref instanceof Uri });
      return JSON.stringify({
        name: 'My Profile',
        settings: JSON.stringify({ settings: '{ // Remote\n"editor.tabSize": 8, "editor.insertSpaces": false, "unknown": "omit", }' }),
        globalState: JSON.stringify({ storage: {
          'test.profiles': JSON.stringify({ count: 9, theme: 'light', unregistered: false, secret: 'light', note: 'private' }),
          'other.extension': '{"key":true}',
        } }),
        extensions: '[]', tasks: 'not applicable',
      });
    },
  });
  subscriptions.push(handler);
  commands.registerCommand('fixture.export', () =>
    commands.executeCommand('workbench.profiles.actions.exportProfile', { selected: ['secret'], approve: true }));
  commands.registerCommand('fixture.dispose', () => { handler.dispose(); message('disposed'); });
  commands.registerCommand('fixture.keys', keys => { globalState.setKeysForSync(keys); message('changed'); });
  commands.registerCommand('fixture.values', () => message({
    theme: globalState.get('theme'), count: globalState.get('count'), flag: workspaceState.get('flag'),
    unregistered: globalState.get('unregistered'), tabSize: workspace.getConfiguration('editor').get('tabSize'),
  }));
};
