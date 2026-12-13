const vscode = require('vscode');

exports.activate = context => {
  const { commands, languages, debug, InlineValueText, InlineValueVariableLookup,
    InlineValueEvaluatableExpression, Range } = vscode;
  const selector = { scheme: 'file', pattern: '**/*.inline' };
  const changed = new vscode.EventEmitter();
  let version = 1, delay = false;
  const inline = languages.registerInlineValuesProvider(selector, {
    onDidChangeInlineValues: changed.event,
    provideInlineValues(doc, range, frame, token) {
      if (delay) {
        delay = false;
        debug.activeDebugConsole.appendLine('Inline provider pending');
        return new Promise(resolve => token.onCancellationRequested(() => {
          debug.activeDebugConsole.appendLine('Inline provider cancelled');
          resolve([new InlineValueText(range, 'stale')]);
        }));
      }
      const result = [];
      for (let line = range.start.line; line <= range.end.line; line++) {
        for (const match of doc.lineAt(line).text.matchAll(/[a-zA-Z]+/g)) {
          const name = match[0];
          const at = new Range(line, match.index, line, match.index + name.length);
          if (name === 'meta') {
            const { start } = frame.stoppedLocation;
            const text = 'v' + version + ' frame ' + frame.frameId + ' at ' + start.line + ':' + start.character;
            result.push(new InlineValueText(at, text), new InlineValueText(at, text));
          } else if (name === 'owner' || name === 'Owner') {
            result.push(new InlineValueVariableLookup(at, undefined, true));
          } else if (name === 'alias') {
            result.push(new InlineValueVariableLookup(at, 'OWNER', false));
          } else if (name === 'eval') {
            result.push(new InlineValueEvaluatableExpression(at, 'computed'));
          } else if (['missing', 'wait', 'echo'].includes(name)) {
            result.push(new InlineValueEvaluatableExpression(at));
          }
        }
      }
      return result.reverse();
    },
  });
  context.subscriptions.push(
    changed, inline,
    commands.registerCommand('inline.change', () => { version++; changed.fire(); }),
    commands.registerCommand('inline.delay', () => { delay = true; debug.activeDebugConsole.appendLine('Armed'); }),
    commands.registerCommand('inline.dispose', () => inline.dispose()),
    commands.registerCommand('inline.hints', () => {
      context.subscriptions.push(languages.registerInlayHintsProvider(selector, {
        provideInlayHints: () => [new vscode.InlayHint(new vscode.Position(0, 0), 'ordinary')],
      }));
    }),
    commands.registerCommand('inline.setting', value =>
      vscode.workspace.getConfiguration('debug').update('inlineValues', value, vscode.ConfigurationTarget.Workspace)),
  );
};
