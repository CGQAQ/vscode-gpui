const v = require('vscode');
exports.activate = context => {
  context.subscriptions.push(v.commands.registerCommand('test.encodingTools', async options => {
    const { operation, paths, replacement, pattern, include, encoding, move } = options;
    if (operation === 'codec') {
      const results = [];
      for (const { path, encoding, text, bytes } of options.items) {
        const args = { uri: path && v.Uri.file(path), encoding };
        try {
          results.push(bytes ? await v.workspace.decode(Uint8Array.from(bytes), args)
            : [...await v.workspace.encode(text, args)]);
        } catch (error) { results.push({ error: error.message }); }
      }
      return v.window.showInformationMessage(JSON.stringify(results));
    }
    if (operation === 'diff') {
      if (options.checkRejection) {
        const edit = new v.WorkspaceEdit();
        edit.insert(v.Uri.file(paths[0]), new v.Position(0, 0), 'valid ');
        edit.insert(v.Uri.file(paths[1]), new v.Position(0, 0), '🌍');
        if (await v.workspace.applyEdit(edit)) throw new Error('Accepted an unrepresentable batch');
      }
      return v.commands.executeCommand('vscode.diff', ...paths.map(path => v.Uri.file(path)), 'Encoded files');
    }
    const hits = [];
    if (operation === 'search2') {
      const stream = v.workspace.findTextInFiles2({ pattern }, { include: [include], encoding });
      for await (const hit of stream.results) {
        if (hit.ranges) hits.push([hit.uri.fsPath, hit.previewText, hit.ranges[0].sourceRange.start.character]);
      }
      await stream.complete;
      return v.window.showInformationMessage(JSON.stringify(hits.sort()));
    }
    if (pattern) {
      await v.workspace.findTextInFiles({ pattern }, { include, encoding }, hit => {
        if (hit.ranges) hits.push([hit.uri.fsPath, hit.preview.text, hit.ranges[0].start.character]);
      });
    }
    if (operation === 'search') return v.window.showInformationMessage(JSON.stringify(hits.sort()));
    const edit = new v.WorkspaceEdit();
    for (const path of paths ?? hits.map(hit => hit[0])) {
      let uri = v.Uri.file(path);
      if (move) {
        edit.renameFile(uri, v.Uri.file(move));
        uri = v.Uri.file(move);
      }
      edit.replace(uri, new v.Range(0, 0, 0, options.end), replacement);
    }
    const ok = await v.workspace.applyEdit(edit);
    return v.window.showInformationMessage(JSON.stringify({ ok, hits }));
  }));
};
