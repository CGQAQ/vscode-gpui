const { tests, workspace, Location, Position, Range, TestRunProfileKind, Uri } = require('vscode');

// Each line of `code.js` has a name, and those of `code.test.js` say what they test.
exports.activate = context => {
  const at = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
  const all = tests.createTestController('related', 'Related');
  context.subscriptions.push(all);
  ['add', 'add again', 'sub'].forEach((name, line) => {
    const test = all.createTestItem(name, name, at('code.test.js'));
    test.range = new Range(line, 0, line, 4);
    all.items.add(test);
  });
  const about = name => [...all.items].map(([, test]) => test).filter(test => test.id.split(' ')[0] === name);
  all.relatedCodeProvider = {
    provideRelatedTests: (document, position) => about(document.lineAt(position).text),
    provideRelatedCode: test => [new Location(at('code.js'), new Position(test.id.startsWith('add') ? 0 : 1, 0))],
  };
  all.createRunProfile('Run', TestRunProfileKind.Run, request => {
    const run = all.createTestRun(request);
    for (const test of request.include ?? []) {
      run.appendOutput('ran ' + test.id + '\r\n');
      run.passed(test);
    }
    run.end();
  }, true);
};
