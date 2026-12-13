const v = require('vscode');
const mime = 'application/vnd.code.tree.demo.drag';
const show = value => v.window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const changed = new v.EventEmitter();
  const nodes = ['source', 'target', 'slow', 'automatic', 'private'].map(id => ({ id, label: id }));
  const provider = {
    onDidChangeTreeData: changed.event,
    getChildren: () => nodes,
    getParent: () => undefined,
    getTreeItem(node) {
      const item = new v.TreeItem(node.label);
      item.id = node.id;
      item.resourceUri = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, node.id + '.txt');
      item.command = { title: 'Open', command: 'demo.open', arguments: [node] };
      return item;
    },
  };

  let release, original, delayed, opened = 0, drags = 0;
  const tree = v.window.createTreeView('demo.Drag', {
    canSelectMany: true,
    treeDataProvider: provider,
    dragAndDropController: {
      dragMimeTypes: ['text/plain'],
      dropMimeTypes: [mime, 'text/plain', 'files'],
      async handleDrag(source, transfer, token) {
        drags++;
        const node = source[0];
        if (node.id === 'automatic') return;
        if (node.id === 'slow') {
          show('waiting');
          await new Promise(resolve => {
            release = resolve;
            token.onCancellationRequested(() => { show('cancelled'); resolve(); });
          });
          if (token.isCancellationRequested) return;
        }
        original = new v.DataTransferItem(source);
        transfer.set(mime, original);
        transfer.set('text/plain', new v.DataTransferItem(node.id));
        if (node.id === 'private') transfer.set('application/test-private', new v.DataTransferItem('hidden'));
      },
      async handleDrop(target, transfer) {
        const item = transfer.get(mime);
        const place = target?.id ?? 'root';
        if (!item) {
          const files = [];
          for (const [type, data] of transfer) {
            const file = data.asFile();
            if (!file) throw new Error('Undeclared tree drop type ' + type);
            if (file.name === 'delayed.txt') {
              delayed = file;
              return show('stored');
            }
            if (file.name === 'slow.txt') {
              show('received');
              await new Promise(resolve => { release = resolve; });
            }
            try {
              const text = new TextDecoder().decode(await file.data());
              files.push({ name: file.name, type, text });
              if (file.name === 'tree file.txt' && text === 'tree file α') {
                nodes[1].label = 'File on ' + place;
                changed.fire();
              }
            } catch (err) { files.push({ error: err.message }); }
          }
          return show({ files, place });
        }
        const same = item === original && nodes.includes(item.value[0]);
        if (same && (target === nodes[1] || !target)) {
          nodes[1].label = 'Dropped on ' + place;
          changed.fire();
        }
        show({ place, same, text: await item.asString(), drags, opened });
      },
    },
  });
  context.subscriptions.push(tree, changed,
    v.commands.registerCommand('demo.status', enabled => {
      tree.title = enabled ? 'Incoming' : 'Drag';
      tree.description = enabled ? 'Local' : undefined;
      tree.message = enabled ? 'Drop a file' : undefined;
      tree.badge = enabled ? { value: 3, tooltip: '3 items' } : undefined;
    }),
    v.commands.registerCommand('demo.delayed', async () => {
      try { await delayed.data(); show('unexpected read'); }
      catch (err) { show(err.message); }
    }),
    v.commands.registerCommand('demo.missing', async () => {
      try { await tree.reveal({ id: 'missing', label: 'missing' }); }
      catch (err) { show(err.message); }
    }),
    v.commands.registerCommand('demo.release', () => release?.()),
    v.commands.registerCommand('demo.dispose', () => tree.dispose()),
    v.commands.registerCommand('demo.open', node => {
      opened++;
      if (node === nodes[0] && opened === 1) node.label = 'Opened once';
      changed.fire();
      show({ opened, source: node === nodes[0] });
    }));
  for (const [id, dropMimeTypes] of [
    ['demo.Receive', ['TEXT/PLAIN', 'text/uri-list', 'application/test-private']],
    ['demo.Reject', ['application/not-supported']],
  ]) {
    context.subscriptions.push(v.window.createTreeView(id, {
      treeDataProvider: { ...provider, onDidChangeTreeData: undefined },
      dragAndDropController: {
        dropMimeTypes, dragMimeTypes: [],
        async handleDrop(target, transfer) {
          show({ id, target: target?.id, data: [...transfer].map(([type, item]) => [type, item.value]) });
        },
      },
    }));
  }
};
