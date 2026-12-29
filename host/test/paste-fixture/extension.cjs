const v = require('vscode');

exports.activate = context => {
  const kind = v.DocumentDropOrPasteEditKind.Text.append('pair');
  const selector = { language: 'javascript', scheme: 'file' };
  const mime = 'application/x-gpui-source';
  let prepared;
  const provider = v.languages.registerDocumentPasteEditProvider(selector, {
    async prepareDocumentPaste(doc, ranges, data, token) {
      const original = ranges.map(range => doc.getText(range)).join('/');
      if (original === 'delay') {
        v.window.showInformationMessage('"preparing"');
        return new Promise(resolve => token.onCancellationRequested(() => {
          v.window.showInformationMessage('"copy cancelled"');
          resolve();
        }));
      }
      prepared = { original };
      data.set(mime, new v.DataTransferItem(prepared));
    },
    async provideDocumentPasteEdits(doc, ranges, data, ctx, token) {
      if (!data.get('text/plain')) return [];
      const text = await data.get('text/plain').asString();
      const item = data.get(mime);
      if (item) {
        if (item.value !== prepared) throw new Error('Prepared item lost identity');
        return [new v.DocumentPasteEdit('source ' + item.value.original, 'Insert prepared source', kind)];
      }
      if (ctx.triggerKind === v.DocumentPasteTriggerKind.Automatic) {
        if (ctx.only !== undefined) throw new Error('Unexpected kind filter');
        if (text === 'plain') return [];
        if (text === 'stalled') return new Promise(resolve => token.onCancellationRequested(() => resolve([])));
        if (text !== 'wait') return [
          new v.DocumentPasteEdit('automatic ' + text, 'First action', kind),
          new v.DocumentPasteEdit('second ' + text, 'Second action', kind.append('ranges')),
        ];
      } else if (ctx.triggerKind !== v.DocumentPasteTriggerKind.PasteAs) throw new Error('Invalid trigger');
      if (text === 'wait') {
        v.window.showInformationMessage('"waiting"');
        return new Promise(resolve => token.onCancellationRequested(() => {
          v.window.showInformationMessage('"cancelled"');
          resolve([]);
        }));
      }
      const pair = new v.DocumentPasteEdit('unresolved', 'Insert linked pair', kind);
      pair.source = text;
      pair.doc = doc;
      const raw = new v.DocumentPasteEdit(JSON.stringify([ctx.only?.value, ...ranges.map(r => doc.getText(r))]),
        'List ranges', kind.append('ranges'));
      raw.yieldTo = [kind];
      return [raw, pair];
    },
    resolveDocumentPasteEdit(edit) {
      if (!edit.source) return;
      if (edit.source === 'broken') throw new Error('No pair for this');
      edit.additionalEdit = new v.WorkspaceEdit();
      edit.additionalEdit.insert(edit.doc.uri, new v.Position(0, 0), '// imported\n');
      edit.insertText = new v.SnippetString().appendPlaceholder(edit.source).appendText(' = ').appendTabstop(1).appendText(';');
      return edit;
    },
  }, { copyMimeTypes: [mime], pasteMimeTypes: ['text/*', mime], providedPasteEditKinds: [kind, kind.append('ranges')] });
  context.subscriptions.push(provider,
    v.commands.registerCommand('test.disposePaste', () => provider.dispose()),
    v.languages.registerDocumentPasteEditProvider(selector, {
      async provideDocumentPasteEdits(doc, ranges, data, ctx) {
        if (ctx.triggerKind !== v.DocumentPasteTriggerKind.PasteAs) throw new Error('Wrong trigger');
        const file = data.get('image/png').asFile();
        if (file.uri && !data.get('text/uri-list')) throw new Error('No URI list');
        const bytes = await file.data();
        return [new v.DocumentPasteEdit(file.name + ' / ' + bytes[0] + ' / ' + !!file.uri,
          'Insert PNG details', kind)];
      },
    }, { pasteMimeTypes: ['image/png'], providedPasteEditKinds: [kind] }));
};
