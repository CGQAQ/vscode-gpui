const { commands, window, workspace, WorkspaceEdit, Position, Uri } = require('vscode');

exports.activate = context => {
  const target = path => Uri.joinPath(workspace.workspaceFolders[0].uri, path);
  const events = [];
  context.subscriptions.push(
    workspace.onDidRenameFiles(e => events.push('rename ' + e.files[0].newUri.path.split('/').pop())),
    workspace.onDidCreateFiles(e => events.push('create ' + e.files[0].path.split('/').pop())),
    workspace.onDidDeleteFiles(e => events.push('delete ' + e.files[0].path.split('/').pop())),
    commands.registerCommand('test.resources', async mode => {
      const edit = new WorkspaceEdit(), start = new Position(0, 0);
      const { uri } = window.activeTextEditor.document;
      const moved = target('src/moved.txt'), generated = target('generated.txt');
      switch (mode) {
        case 'overwrite':
          edit.createFile(generated, { overwrite: true, contents: new Uint8Array([0, 1, 255]) });
          break;
        case 'deleteMoved':
          edit.renameFile(generated, moved);
          edit.deleteFile(moved);
          break;
        case 'delete': edit.deleteFile(generated); break;
        case 'confirm': edit.insert(uri, start, 'changed', { needsConfirmation: true, label: 'Fix' }); break;
        case 'outside': edit.renameFile(uri, target('../escape')); break;
        case 'conflict': edit.renameFile(uri, generated); break;
        case 'ignore':
          edit.createFile(generated, { ignoreIfExists: true });
          edit.renameFile(uri, generated, { ignoreIfExists: true });
          edit.deleteFile(moved, { ignoreIfNotExists: true });
          break;
        default:
          edit.insert(uri, start, 'pre ');
          edit.renameFile(uri, moved);
          edit.insert(moved, new Position(0, 4), 'post ');
          edit.createFile(generated, { contents: Buffer.from('\uFEFF😀 base\r\n') });
          edit.insert(generated, new Position(0, 3), 'new ');
      }
      const resourceEdit = await workspace.applyEdit(edit);
      return window.showInformationMessage(JSON.stringify({ resourceEdit, events: events.splice(0) }));
    }),
  );
};
