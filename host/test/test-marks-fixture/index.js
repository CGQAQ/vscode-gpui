const { Range, TestMessage, TestRunProfileKind, TestTag, commands, tests, window, workspace, Uri } = require('vscode');

// Tests of one file, some of them on the same line. Those in the group are only
// found when somebody asks for the tests of that file.
exports.activate = context => {
  const controller = tests.createTestController('marks', 'Marks');
  context.subscriptions.push(controller);
  const uri = Uri.joinPath(workspace.workspaceFolders[0].uri, 'test.js');
  const slow = new TestTag('slow');
  const item = (id, label, line, column = 0) => {
    const test = controller.createTestItem(id, label, uri);
    if (line !== undefined) test.range = new Range(line, column, line, column + 4);
    return test;
  };
  const math = item('math', '$(beaker) Math', 0);
  const adds = item('adds', 'adds', 1, 2);
  const small = item('small', 'Small');
  const big = item('big', 'Big');
  const each = [item('case', 'case', 3, 2), item('case', 'case', 3, 2)];
  each[1].sortText = 'a';
  each[1].tags = [slow];
  math.canResolveChildren = true;
  controller.resolveHandler = test => {
    if (test !== math) return;
    small.children.add(each[0]);
    big.children.add(each[1]);
    math.children.replace([adds, small, big]);
  };
  controller.items.add(math);
  const leaves = list => list.flatMap(test => test.children.size ? leaves([...test.children].map(([, child]) => child)) : test);
  const execute = (label, wrong) => request => {
    const run = controller.createTestRun(request, label);
    for (const test of leaves(request.include ?? [math])) {
      if (test === wrong) run.failed(test, new TestMessage('Wrong sum'));
      else run.passed(test, 1);
    }
    run.appendOutput(label + ': ' + leaves(request.include ?? [math]).map(test => test.label).join(', '));
    run.end();
  };
  controller.createRunProfile('Run', TestRunProfileKind.Run, execute('Run', each[0]), true);
  controller.createRunProfile('Debug', TestRunProfileKind.Debug, execute('Debug'), true);
  controller.createRunProfile('Slow', TestRunProfileKind.Run, execute('Slow'), false, slow);
  const on = (id, run) => context.subscriptions.push(commands.registerCommand(id, run));
  const path = test => test ? [...path(test.parent), test.label] : [];
  on('marks.path', test => { window.showInformationMessage(path(test).join(' > ')); });
  on('marks.move', () => { adds.range = new Range(2, 2, 2, 6); });
  on('marks.retire', () => controller.invalidateTestResults(adds));
};
