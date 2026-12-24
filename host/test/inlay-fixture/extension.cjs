const {
  commands, languages, window, EventEmitter, InlayHint, InlayHintKind, InlayHintLabelPart,
  Location, MarkdownString, Position, Range, TextEdit,
} = require('vscode');

const report = value => window.showInformationMessage(JSON.stringify(value));
const selector = { scheme: 'file', language: 'javascript', pattern: '**/inlays.js' };

exports.activate = context => {
  const changes = new EventEmitter();
  let changed = false, pause = false, resolves = false;
  const provider = languages.registerInlayHintsProvider(selector, {
    onDidChangeInlayHints: changes.event,
    provideInlayHints(doc, range, token) {
      if (pause) {
        pause = false;
        return new Promise(resolve => {
          token.onCancellationRequested(() => {
            report('cancelled');
            resolve([]);
          });
          report('waiting');
        });
      }
      const text = doc.getText();
      if (text === 'many') {
        return Array.from({ length: 2010 }, (_, i) =>
          new InlayHint(new Position(0, 0), i ? String(i) : 'x'.repeat(257)));
      }
      if (text.startsWith('🐈')) return [
        new InlayHint(new Position(0, 1), 'split'),
        new InlayHint(new Position(0, 2), 'label\nwith\tcontrols'),
        new InlayHint(new Position(0, 200), 'past line'),
      ];
      const start = text.indexOf('size');
      if (start < 0 || !text.includes('42')) return [];
      const at = doc.positionAt(start + 4);
      const label = new InlayHintLabelPart(changed ? 'float' : 'number');
      label.location = new Location(doc.uri, new Range(doc.positionAt(start), at));
      label.command = { command: 'test.changeInlays', title: 'Update hints', arguments: [42] };
      const type = new InlayHint(at, [new InlayHintLabelPart(': '), label], InlayHintKind.Type);
      type.tooltip = new MarkdownString('**inferred**');
      type.textEdits = [TextEdit.insert(at, ': ' + label.value)];
      const parameter = new InlayHint(doc.positionAt(text.indexOf('42')), changed ? 'input:' : 'value:',
        InlayHintKind.Parameter);
      parameter.paddingRight = true;
      return [parameter, type].filter(item => range.contains(item.position));
    },
    resolveInlayHint(hint) {
      if (!resolves) throw new Error('Inlay queries must not resolve eagerly');
      if (hint.label === 'value:') hint.tooltip = 'The value';
      return hint;
    },
  });
  const target = doc => new Location(doc.uri, new Range(0, 0, 0, 5));
  context.subscriptions.push(
    languages.registerDefinitionProvider(selector, { provideDefinition: doc => target(doc) }),
    languages.registerHoverProvider(selector, {
      provideHover: (doc, position) => ({ contents: [`hover at ${position.line}:${position.character}`] }),
    }),
    commands.registerCommand('test.resolveInlays', () => {
      resolves = true;
      return report('resolves');
    }),
  );
  context.subscriptions.push(
    changes, provider,
    commands.registerCommand('test.changeInlays', () => {
      changed = !changed;
      changes.fire();
    }),
    commands.registerCommand('test.removeInlays', () => provider.dispose()),
    commands.registerCommand('test.pauseInlays', () => {
      pause = true;
      return report('armed');
    }),
    commands.registerCommand('test.inlayApi', async () => {
      const doc = window.activeTextEditor.document;
      const range = new Range(new Position(0, 0), doc.positionAt(doc.getText().length));
      const hints = await commands.executeCommand('vscode.executeInlayHintProvider', doc.uri, range);
      const type = hints[0], part = type?.label[1];
      return report({
        count: hints.length, typed: type instanceof InlayHint && part instanceof InlayHintLabelPart,
        label: part?.value, kind: type?.kind, at: type?.position.character,
        file: part?.location?.uri.fsPath, command: part?.command?.command, args: part?.command?.arguments,
        tooltip: type?.tooltip?.value, edit: type?.textEdits?.[0].newText, parameter: hints[1]?.label,
      });
    }),
  );
};
