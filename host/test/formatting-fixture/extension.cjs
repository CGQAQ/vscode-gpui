const { commands, languages, Range, TextEdit, window, workspace } = require('vscode');

const selector = { scheme: 'file', language: 'javascript', pattern: '**/formatting.js' };
const report = value => window.showInformationMessage(JSON.stringify(value));
const describe = range => [range.start.line, range.start.character, range.end.line, range.end.character];
const space = text => text.replace(/ *= */g, ' = ');

exports.activate = context => {
  const calls = [];
  let resume;
  async function replace(doc, range, opts, kind) {
    calls.push([kind, describe(range), opts.tabSize, opts.insertSpaces]);
    const text = space(doc.getText(range));
    if (doc.lineAt(0).text === '// wait') {
      await new Promise(resolve => {
        resume = resolve;
        report('waiting');
      });
    }
    return [TextEdit.replace(range, kind === 'document' ? '// formatted\n' + text : text)];
  }
  const document = languages.registerDocumentFormattingEditProvider(selector, {
    provideDocumentFormattingEdits(doc, opts) {
      return replace(doc, new Range(0, 0, doc.lineCount - 1, doc.lineAt(doc.lineCount - 1).text.length), opts, 'document');
    },
  });
  const range = languages.registerDocumentRangeFormattingEditProvider(selector, {
    provideDocumentRangeFormattingEdits: (doc, target, opts) => replace(doc, target, opts, 'range'),
    async provideDocumentRangesFormattingEdits(doc, targets, opts) {
      return (await Promise.all(targets.map(target => replace(doc, target, opts, 'ranges')))).flat();
    },
  });
  // This one also rewrites the next line, so two of its results can overlap.
  function registerWide() {
    range.dispose();
    context.subscriptions.push(languages.registerDocumentRangeFormattingEditProvider(selector, {
      provideDocumentRangeFormattingEdits(doc, target, opts) {
        const end = Math.min(target.end.line + 1, doc.lineCount - 1);
        return replace(doc, new Range(target.start.line, 0, end, doc.lineAt(end).text.length), opts, 'wide');
      },
    }));
    return report('registered');
  }
  context.subscriptions.push(
    document, range,
    commands.registerCommand('test.formatSelection', () => commands.executeCommand('editor.action.formatSelection')),
    commands.registerCommand('test.wideFormatter', registerWide),
    commands.registerCommand('test.setDefaultFormatter', async id => {
      await workspace.getConfiguration('editor').update('defaultFormatter', id, false);
      return report('updated');
    }),
    commands.registerCommand('test.resumeFormatting', () => resume()),
    commands.registerCommand('test.formattingCalls', () => report(calls)),
    commands.registerCommand('test.disposeFormatter', kind => {
      (kind === 'document' ? document : range).dispose();
      return report('disposed');
    }),
    commands.registerCommand('test.formattingApi', async ({ at, options } = {}) => {
      const { document } = window.activeTextEditor;
      const edits = at
        ? await commands.executeCommand('vscode.executeFormatRangeProvider', document.uri, new Range(...at), options)
        : await commands.executeCommand('vscode.executeFormatDocumentProvider', document.uri, options);
      return report(edits?.map(e => [e instanceof TextEdit, e.range instanceof Range, describe(e.range), e.newText]) ?? null);
    }),
  );
};
