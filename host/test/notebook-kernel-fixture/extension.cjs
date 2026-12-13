const v = require('vscode');
const type = 'gpui.text-notebook';
const message = value => v.window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const sourceChanged = new v.EventEmitter();
  const variablesChanged = new v.EventEmitter();
  const kernel = v.notebooks.createNotebookController('whole', type, 'Whole Notebook');
  const hidden = v.notebooks.createNotebookController('disabled', type, 'Hidden');
  const detection = v.notebooks.createNotebookControllerDetectionTask(type);
  let execution, revision = 0, version = 0;
  kernel.executeHandler = (_, book) => {
    execution = kernel.createNotebookExecution(book);
    execution.start();
  };
  kernel.interruptHandler = () => {
    execution.end();
    execution = undefined;
  };
  kernel.variableProvider = {
    onDidChangeVariables: variablesChanged.event,
    async *provideVariables(book, parent, kind, start) {
      if (!parent) {
        yield { variable: { name: 'rows', value: 'rows-' + revision, type: 'array', expression: 'table.rows' },
          hasNamedChildren: true, indexedChildrenCount: 103 };
      } else if (kind === v.NotebookVariablesRequestKind.Named) {
        yield { variable: { name: 'length', value: '103' } };
      } else {
        for (let i = start; i < 103; i++) yield { variable: { name: parent.name + '[' + i + ']', value: String(i) } };
      }
    },
  };
  const opened = v.workspace.onDidOpenNotebookDocument(book => {
    if (book.notebookType !== type) return;
    kernel.updateNotebookAffinity(book, v.NotebookControllerAffinity.Preferred);
    hidden.updateNotebookAffinity(book, v.NotebookControllerAffinity2.Hidden);
  });
  const provider = v.notebooks.registerKernelSourceActionProvider(type, {
    onDidChangeNotebookKernelSourceActions: sourceChanged.event,
    provideNotebookKernelSourceActions() {
      const result = [{ label: 'Choose remote ' + version, command: { title: 'Connect', command: 'test.remoteKernel', arguments: [version] } }];
      if (version) result.push({ label: 'Choose local', command: 'test.localKernel' });
      return result;
    },
  });
  const command = (id, fn) => context.subscriptions.push(v.commands.registerCommand(id, fn));
  command('test.remoteKernel', n => { message({ connected: n }); return kernel.id; });
  command('test.localKernel', book => {
    message({ current: book === v.window.activeNotebookEditor.notebook });
    return kernel.id;
  });
  command('test.discoveryDone', () => detection.dispose());
  command('test.removeSources', () => { provider.dispose(); message({ removed: true }); });
  command('test.sourcesChanged', () => { version++; sourceChanged.fire(); });
  command('test.variablesChanged', () => { revision++; variablesChanged.fire(v.window.activeNotebookEditor.notebook); });
  command('test.chooseController', () => v.commands.executeCommand('notebook.selectKernel',
    { notebookEditor: v.window.activeNotebookEditor, id: kernel.id, extension: context.extension.id }));
  command('test.variables', async () => message(await v.commands.executeCommand('vscode.executeNotebookVariableProvider',
    v.window.activeNotebookEditor.notebook.uri)));
  command('test.disposeKernel', () => kernel.dispose());
  command('test.clearAffinity', () => {
    const book = v.window.activeNotebookEditor.notebook;
    kernel.updateNotebookAffinity(book, v.NotebookControllerAffinity.Default);
    message({ reset: true });
  });
  command('test.cancelWithoutEnd', () => {
    kernel.interruptHandler = () => { execution = undefined; };
    message({ ready: true });
  });
  context.subscriptions.push(detection, opened, provider, sourceChanged, variablesChanged, kernel, hidden);
};
