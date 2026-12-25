const vscode = require('vscode');
const { Location, Position, Range, TestMessage, TestMessageStackFrame, TestRunProfileKind, Uri } = vscode;

// Two files with tests that pass, fail in several ways and write output.
exports.activate = context => {
  const controller = vscode.tests.createTestController('results', 'Results');
  context.subscriptions.push(controller);
  const root = vscode.workspace.workspaceFolders[0].uri;
  const math = Uri.joinPath(root, 'math.test.js');
  const text = Uri.joinPath(root, 'text.test.js');
  const slow = new vscode.TestTag('slow');
  const add = (parent, id, label, uri, line, tags = []) => {
    const item = controller.createTestItem(id, label, uri);
    if (line !== undefined) item.range = new Range(line, 0, line, 4);
    item.tags = tags;
    parent.add(item);
    return item;
  };
  const maths = add(controller.items, 'math', 'Math', math);
  const adds = add(maths.children, 'adds', 'adds numbers', math, 3);
  const divides = add(maths.children, 'divides', 'divides numbers', math, 6, [slow]);
  const texts = add(controller.items, 'text', 'Text', text);
  const joins = add(texts.children, 'joins', 'joins lines', text, 1);
  const trims = add(texts.children, 'trims', 'trims lines', text, 4, [slow]);

  const at = (uri, line, column, length) => new Location(uri, new Range(line, column, line, column + length));
  let fixed = false;
  async function execute(request, token, name) {
    const run = controller.createTestRun(request, name);
    const cases = items => items.flatMap(item => item.children.size ? cases([...item.children].map(([, child]) => child)) : item);
    const without = new Set(cases(request.exclude ?? []));
    const wanted = new Set(cases(request.include ?? [maths, texts]).filter(item => !without.has(item)));
    run.appendOutput('\x1b[1mStarting\x1b[0m ' + wanted.size + ' tests\r\n', new Location(math, new Position(0, 0)));
    for (const item of wanted) {
      run.started(item);
      if (item === adds) {
        run.appendOutput('\x1b[32madded\x1b[0m 1 and 2\r\n', new Location(math, item.range), item);
        run.passed(item, 4);
      } else if (item === divides) {
        const wrong = new TestMessage('\x1b[31mCannot divide\x1b[0m by zero');
        wrong.location = at(math, 7, 2, 11);
        wrong.stackTrace = [
          new TestMessageStackFrame('divide', math, new Position(1, 9)),
          new TestMessageStackFrame('runner', Uri.joinPath(root, 'missing.js'), new Position(4, 2)),
          new TestMessageStackFrame('native code'),
        ];
        run.failed(item, wrong, 12);
      } else if (item === joins) {
        if (fixed) run.passed(item, 2);
        else {
          const lines = TestMessage.diff('Lines differ', 'one\ntwo\nthree', 'one\n2\nthree');
          lines.location = at(text, 2, 2, 9);
          const rich = new TestMessage(new vscode.MarkdownString('Use **join** instead.\n\n- `one`\n- `two`'));
          rich.location = at(text, 2, 2, 9);
          run.failed(item, [lines, rich], 3);
        }
      } else if (item === trims) run.skipped(item);
    }
    run.end();
  }
  const profile = (label, kind, name) => controller.createRunProfile(label, kind,
    (request, token) => request.continuous ? undefined : execute(request, token, name), true, undefined, kind === TestRunProfileKind.Run);
  profile('Run', TestRunProfileKind.Run, 'Node tests');
  profile('Debug', TestRunProfileKind.Debug, 'Debugged tests');
  context.subscriptions.push(vscode.commands.registerCommand('results.fix', () => { fixed = true; vscode.window.showInformationMessage('Fixed'); }));
};
