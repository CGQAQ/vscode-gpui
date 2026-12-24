// A kernel for lines like `name = [1, 2]`, which knows the names afterwards.
const v = require('vscode');
const type = 'gpui.text-notebook';
const message = value => v.window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  const names = new Map();
  const changed = new v.EventEmitter();
  let questions = 0;
  const kernel = v.notebooks.createNotebookController('names', type, 'Names');
  kernel.supportedLanguages = ['javascript', 'python'];
  kernel.executeHandler = async cells => {
    for (const cell of cells) {
      const run = kernel.createNotebookCellExecution(cell);
      run.start(Date.now());
      for (const [, name, value] of cell.document.getText().matchAll(/^(\w+) = (.+)$/gm)) names.set(name, JSON.parse(value));
      run.end(true, Date.now());
    }
  };
  const row = (name, content) => {
    const isTree = typeof content === 'object' && content !== null, isList = Array.isArray(content);
    return {
      variable: { name, content, value: isList ? `${content.length} items` : JSON.stringify(content),
        type: isList ? 'list' : typeof content, expression: name, language: 'javascript' },
      hasNamedChildren: isTree && !isList, indexedChildrenCount: isList ? content.length : 0,
    };
  };
  kernel.variableProvider = {
    onDidChangeVariables: changed.event,
    async *provideVariables(_book, parent, kind, start) {
      questions++;
      if (!parent) for (const [name, value] of names) yield row(name, value);
      else if (kind === v.NotebookVariablesRequestKind.Indexed) {
        for (let i = start; i < parent.content.length; i++) yield row(`[${i}]`, parent.content[i]);
      } else if (!Array.isArray(parent.content)) for (const [name, value] of Object.entries(parent.content)) yield row(name, value);
    },
  };
  const active = () => v.window.activeNotebookEditor.notebook;
  const operations = {
    set(name, value, count) {
      names.set(name, count ? Array.from({ length: count }, (_, i) => value + i) : value);
      changed.fire(active());
    },
    questions: () => message({ questions }),
    async repl(label) {
      const book = await v.workspace.openNotebookDocument(type, new v.NotebookData([]));
      await v.window.showNotebookDocument(book, { asRepl: label });
    },
    values() {
      context.subscriptions.push(v.languages.registerInlineValuesProvider('javascript', {
        provideInlineValues(document, range, { stoppedLocation: { end } }) {
          return [new v.InlineValueText(range, `${document.lineCount} lines to ${end.line}:${end.character}`),
            new v.InlineValueVariableLookup(new v.Range(0, 0, 0, 1), 'a'),
            new v.InlineValueVariableLookup(new v.Range(0, 0, 0, 1), 'nobody'),
            new v.InlineValueEvaluatableExpression(new v.Range(0, 0, 0, 1), 'a + 1')];
        },
      }));
      message({ registered: true });
    },
    run: id => v.commands.executeCommand(id),
  };
  context.subscriptions.push(changed, kernel,
    v.commands.registerCommand('test.names', (name, ...args) => operations[name](...args)),
    v.commands.registerCommand('test.showRows', variable => message(variable)));
};
