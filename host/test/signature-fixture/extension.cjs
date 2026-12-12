const {
  commands, languages, window, MarkdownString, ParameterInformation, SignatureHelp, SignatureInformation,
} = require('vscode');

const selector = { scheme: 'file', language: 'javascript', pattern: '**/signatures.js' };
const report = value => window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const calls = [];
  const issued = new WeakSet();
  const provider = languages.registerSignatureHelpProvider(selector, {
    provideSignatureHelp(doc, pos, token, ctx) {
      const previous = ctx.activeSignatureHelp;
      calls.push([ctx.triggerKind, ctx.triggerCharacter, ctx.isRetrigger,
        previous?.activeSignature, issued.has(previous)]);
      const prefix = doc.lineAt(pos.line).text.slice(0, pos.character);
      if (prefix === 'wait(') {
        return new Promise(resolve => {
          token.onCancellationRequested(() => {
            report('cancelled');
            resolve();
          });
          report('waiting');
        });
      }
      if (!/^pair\([^)]*$/.test(prefix)) return;
      const result = new SignatureHelp();
      const first = new SignatureInformation('pair(😀left, right)', new MarkdownString('Make a **pair**.'));
      first.parameters = [
        new ParameterInformation('😀left', 'First value.'),
        new ParameterInformation([13, 18], new MarkdownString('Second **value**.')),
      ];
      const second = new SignatureInformation('pair(first, second)', 'Alternate overload.');
      second.parameters = [new ParameterInformation('first'), new ParameterInformation('second')];
      result.signatures = [first, second];
      result.activeSignature = previous?.activeSignature ?? 0;
      result.activeParameter = prefix.includes(',') ? 1 : 0;
      second.activeParameter = result.activeParameter;
      issued.add(result);
      return result;
    },
  }, { triggerCharacters: ['('], retriggerCharacters: [','] });
  context.subscriptions.push(
    provider,
    commands.registerCommand('test.triggerSignature', () => commands.executeCommand('editor.action.triggerParameterHints')),
    commands.registerCommand('test.signatureContexts', () => report(calls)),
    commands.registerCommand('test.signatureDispose', () => provider.dispose()),
    commands.registerCommand('test.signatureApi', async () => {
      const editor = window.activeTextEditor;
      const help = await commands.executeCommand('vscode.executeSignatureHelpProvider',
        editor.document.uri, editor.selection.active, '?');
      const first = help.signatures[0];
      return report([first.label, first.parameters[1].label, first.documentation instanceof MarkdownString]);
    }),
  );
};
