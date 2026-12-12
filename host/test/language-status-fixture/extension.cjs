const { commands, window, languages, LanguageStatusSeverity } = require('vscode');
exports.activate = context => {
  const report = value => window.showInformationMessage(JSON.stringify(value));
  const payload = { privateValue: Symbol('private') };
  const register = (id, handler) => context.subscriptions.push(commands.registerCommand('languageState.' + id, handler));
  register('start', () => {
    const ready = languages.createLanguageStatusItem('ready', ['javascript', 'plaintext']);
    ready.text = '$(check) Language server ready';
    const index = languages.createLanguageStatusItem('index', [
      { language: 'javascript', scheme: 'file', pattern: '**/*.js' },
      { language: 'plaintext', scheme: 'file', pattern: '**/*.txt' },
    ]);
    index.name = 'Workspace index';
    index.text = 'Index out of date';
    index.detail = 'Scanning workspace files';
    index.busy = true;
    index.severity = LanguageStatusSeverity.Warning;
    index.command = { command: 'languageState.run', title: 'Rebuild index', arguments: [payload] };
    context.subscriptions.push(ready, index);
    register('run', arg => report(['rebuild', arg === payload]));
    register('replace', () => {
      index.busy = false;
      index.severity = LanguageStatusSeverity.Error;
      index.command = { command: 'languageState.run', title: 'Retry', arguments: [{}] };
    });
    register('remove', () => index.dispose());
    register('done', () => report('done'));
  });
};
