const v = require('vscode');
const say = value => v.window.showInformationMessage(JSON.stringify(value));
const { CommandInformation: command, SettingInformation: setting } = v.RelatedInformationType;
const { EMBEDDED, LLM_RANKED, CANCELED } = v.SettingsSearchResultKind;

exports.activate = context => {
  const calls = [];
  let registrations, mode, stale;
  async function receive(query, token, name, options) {
    calls.push({ name, options, expected: query === 'private-input' });
    if (mode === 'block') {
      say('running');
      token.onCancellationRequested(() => say('cancelled by host'));
      await new Promise(() => {});
    }
    if (mode === 'throw') throw new Error('private-provider-error');
  }
  function register() {
    registrations = v.Disposable.from(
      v.ai.registerRelatedInformationProvider(command, {
        async provideRelatedInformation(query, token) {
          await receive(query, token, 'commands');
          return [
            { type: command, command: 'test.neverRun', weight: 1, other: 'private-output' },
            { type: command, command: 'workbench.action.openSettings', weight: 2 },
            { type: command, command: 'invalid', weight: Infinity },
            { type: setting, setting: 'wrong.type', weight: 1 },
          ];
        },
      }),
      v.ai.registerRelatedInformationProvider(setting, {
        async provideRelatedInformation(query, token) {
          await receive(query, token, 'settings');
          return [{ type: setting, setting: 'files.autoSave', weight: 3 }];
        },
      }),
      v.ai.registerSettingsSearchProvider({
        async provideSettingsSearchResults(query, options, progress, token) {
          await receive(query, token, 'search', options);
          const report = (kind, ...settings) => progress.report({ query, kind, settings });
          progress.report({ query: 'other', kind: LLM_RANKED, settings: ['wrong.query'] });
          report(EMBEDDED, 'editor.tabSize', 'files.autoSave', 'invalid\nkey', 'files.autoSave');
          report(EMBEDDED, 'editor.fontSize', 'workbench.editor.enablePreview', 'files.encoding', 'files.eol');
          if (mode === 'cancel') return report(CANCELED);
          if (mode === 'first') stale = () => report(LLM_RANKED, 'stale.value');
          else if (mode === 'repeat') stale();
          else report(LLM_RANKED, 'editor.fontSize', 'editor.tabSize');
        },
      }),
    );
    context.subscriptions.push(registrations);
  }
  register();
  context.subscriptions.push(v.commands.registerCommand('test.neverRun', () => say('unexpected invocation')));
  context.subscriptions.push(v.commands.registerCommand('test.providers', (op, value) => {
    if (op === 'calls') return say(calls.splice(0));
    if (op === 'mode') mode = value;
    if (op === 'dispose' || op === 'replace') registrations.dispose();
    if (op === 'replace') register();
    say('done');
  }));
};
