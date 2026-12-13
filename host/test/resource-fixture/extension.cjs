const { commands, window, workspace, WorkspaceEdit, Position, Uri } = require('vscode');

exports.activate = context => {
  const target = path => Uri.joinPath(workspace.workspaceFolders[0].uri, path);
  const events = [];
  context.subscriptions.push(
    commands.registerCommand('test.participants', () => {
      const contribute = async (operation, uris) => {
        const names = uris.map(uri => uri.path.split('/').pop()).join(',');
        if (names === 'timeout') return new Promise(() => {});
        const edit = new WorkspaceEdit();
        const references = target('refs.txt');
        if (names === 'preload') await workspace.openTextDocument(references);
        edit.insert(references, new Position(0, 0), operation + ' ' + names + '\n');
        return edit;
      };
      context.subscriptions.push(
        workspace.onWillCreateFiles(e => e.waitUntil(contribute('creating', e.files))),
        workspace.onWillDeleteFiles(e => e.waitUntil(contribute('deleting', e.files))),
        workspace.onWillRenameFiles(e => e.waitUntil(contribute('renaming', e.files.map(f => f.newUri)))),
      );
      return window.showInformationMessage('"listening"');
    }),
    workspace.onDidRenameFiles(e => events.push('rename ' + e.files[0].newUri.path.split('/').pop())),
    workspace.onDidCreateFiles(e => events.push('create ' + e.files[0].path.split('/').pop())),
    workspace.onDidDeleteFiles(e => events.push('delete ' + e.files[0].path.split('/').pop())),
    commands.registerCommand('test.resources', async mode => {
      const edit = new WorkspaceEdit(), start = new Position(0, 0);
      const { uri } = window.activeTextEditor.document;
      const moved = target('src/moved.txt'), generated = target('generated.txt');
      switch (mode) {
        case 'folder':
          edit.insert(target('src/a.txt'), start, 'before ');
          edit.renameFile(target('src'), target('renamed'));
          edit.insert(target('renamed/a.txt'), start, 'after ');
          edit.insert(target('renamed/b.txt'), start, 'after ');
          break;
        case 'replaceFolder': edit.renameFile(uri, target('src'), { overwrite: true }); break;
        case 'deleteFolder': edit.deleteFile(target('src'), { recursive: true }); break;
        case 'batch':
          edit.createFile(target('first'));
          edit.createFile(target('second'));
          break;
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
