const v = require('vscode');

exports.activate = context => {
  const provider = v.languages.registerDocumentDropEditProvider('javascript', {
    async provideDocumentDropEdits(doc, position, transfer, token) {
      const list = (await transfer.get('text/uri-list').asString()).split('\r\n');
      const files = [...transfer].map(([, item]) => item.asFile()).filter(Boolean);
      if (files.some((f, i) => f.uri.toString() !== list[i].split('#')[0])) throw new Error('Missing URI');
      const labels = [], { fragment } = v.Uri.parse(list[0]);
      for (const file of files) {
        const bytes = await file.data();
        labels.push(file.name + ':' + bytes[0]);
      }
      if (fragment) labels.push(fragment);
      if (files[0]?.name === 'wait') {
        v.window.showInformationMessage('"waiting"');
        return new Promise(resolve => token.onCancellationRequested(() => {
          v.window.showInformationMessage('"cancelled"');
          resolve([]);
        }));
      }
      const text = new v.SnippetString().appendText('[' + position.character + '] ').appendPlaceholder(labels.join(','));
      const edit = new v.DocumentDropEdit(text, 'Insert file info', new v.DocumentDropOrPasteEditKind('file.details'));
      edit.doc = doc;
      return edit;
    },
    resolveDocumentDropEdit(edit) {
      edit.additionalEdit = new v.WorkspaceEdit();
      edit.additionalEdit.insert(edit.doc.uri, new v.Position(0, 0), '// dropped\n');
      return edit;
    },
  }, { dropMimeTypes: ['files'] });
  context.subscriptions.push(provider, v.commands.registerCommand('test.dropOff', () => {
      provider.dispose();
      v.window.showInformationMessage('"disposed"');
    }),
    v.languages.registerDocumentDropEditProvider('javascript', {
      provideDocumentDropEdits() { throw new Error('Unexpected audio provider call'); },
    }, { dropMimeTypes: ['audio/*'] }));
};
