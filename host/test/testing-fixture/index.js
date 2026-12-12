const vscode = require('vscode');

exports.activate = context => {
  const controller = vscode.tests.createTestController('fixture-tests', 'Fixture tests');
  context.subscriptions.push(controller);
  const uri = vscode.Uri.joinPath(vscode.workspace.workspaceFolders[0].uri, 'test.js');
  const suite = controller.createTestItem('suite', 'Suite', uri);
  suite.canResolveChildren = true;
  const ok = controller.createTestItem('ok', 'Passing', uri);
  ok.range = new vscode.Range(2, 3, 2, 9);
  const fail = controller.createTestItem('fail', 'Failing', uri);
  const wait = controller.createTestItem('wait', 'Cancellable', uri);
  controller.resolveHandler = item => {
    if (!item) controller.items.add(suite);
    else if (item === suite) suite.children.replace([ok, fail, wait]);
  };
  controller.refreshHandler = () => {
    suite.label = 'Refreshed';
    suite.children.delete(wait.id);
  };
  controller.createRunProfile('Debug', vscode.TestRunProfileKind.Debug, request => {
    const run = controller.createTestRun(request, 'Debug task');
    run.passed(suite);
    run.end();
  }, true);
  controller.createRunProfile('Coverage', vscode.TestRunProfileKind.Coverage, request => {
    const run = controller.createTestRun(request);
    run.addCoverage(new vscode.FileCoverage(uri, new vscode.TestCoverageCount(3, 5)));
    run.end();
  }, true);
  controller.createRunProfile('Alternate', vscode.TestRunProfileKind.Run, () => {
    throw new Error('Expected default profile');
  });
  controller.createRunProfile('Run', vscode.TestRunProfileKind.Run, async (request, token) => {
    const run = controller.createTestRun(request);
    try {
      for (const test of request.include ?? [ok, fail]) {
        run.started(test);
        if (test === wait) {
          await new Promise(resolve => token.onCancellationRequested(resolve));
          run.appendOutput('Cancelled\r\n');
          run.skipped(test);
        } else if (test === fail) {
          run.failed(test, vscode.TestMessage.diff('wrong result', '1', '2'), 9);
        } else {
          run.appendOutput('All good\r\n');
          run.passed(test, 7);
        }
      }
    } finally {
      run.end();
    }
  }, true);
  context.subscriptions.push(vscode.commands.registerCommand('fixture.detachedTests', () => {
    const run = controller.createTestRun(new vscode.TestRunRequest([ok]));
    run.errored(ok, new vscode.TestMessage('outside run'));
    run.end();
  }));
};
