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
  const coverageProfile = controller.createRunProfile('Coverage', vscode.TestRunProfileKind.Coverage, request => {
    const run = controller.createTestRun(request);
    run.addCoverage(new vscode.FileCoverage(uri, new vscode.TestCoverageCount(3, 5)));
    run.end();
  }, true);
  coverageProfile.loadDetailedCoverage = (_run, report) => report.uri.toString() === uri.toString()
    ? [new vscode.StatementCoverage(9, new vscode.Position(1, 7))] : [];
  controller.createRunProfile('Alternate', vscode.TestRunProfileKind.Run, () => {
    throw new Error('Expected default profile');
  });
  const profile = controller.createRunProfile('Run', vscode.TestRunProfileKind.Run, async (request, token) => {
    if (request.continuous) {
      const test = request.include?.[0] ?? suite;
      let n = 0;
      const execute = text => {
        if (token.isCancellationRequested) return;
        const run = controller.createTestRun(request, 'Continuous ' + test.label + ' #' + ++n);
        run.started(test);
        if (text === 'hold') {
          run.token.onCancellationRequested(() => {
            run.appendOutput('Current run cancelled\r\n');
            run.skipped(test);
            run.end();
          });
          return;
        }
        if (text === 'fail') run.failed(test, new vscode.TestMessage('Changed input failed'));
        else run.passed(test, n);
        run.end();
      };
      const changes = vscode.workspace.onDidChangeTextDocument(({ document }) => execute(document.getText()));
      token.onCancellationRequested(() => {
        changes.dispose();
        vscode.window.showInformationMessage('Stopped watching ' + test.label);
      });
      execute('initial');
      return;
    }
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
  }, true, undefined, true);
  const command = (id, handler) => context.subscriptions.push(vscode.commands.registerCommand(id, handler));
  let observed = 0;
  context.subscriptions.push(vscode.tests.onDidChangeTestResults(() => ++observed));
  command('fixture.results', async () => {
    const results = vscode.tests.testResults;
    const latest = results[0];
    const flatten = nodes => nodes.flatMap(t => [t, ...flatten(t.children)]);
    const items = flatten(latest?.results ?? []).map(t => ({
      id: t.id, label: t.label, states: t.taskStates.map(s => ({
        state: s.state, duration: s.duration, messages: s.messages.map(m => m.message),
      })),
    }));
    const coverage = await latest?.getDetailedCoverage?.(uri);
    vscode.window.showInformationMessage(JSON.stringify({ observed, count: results.length, items,
      coverage: coverage?.map(c => c.executed) }));
  });
  command('fixture.temporaryRun', () => {
    const run = controller.createTestRun(new vscode.TestRunRequest([ok]), 'Temporary', false);
    run.passed(ok);
    run.end();
  });
  command('fixture.concurrentTasks', () => {
    const request = new vscode.TestRunRequest([ok]);
    const first = controller.createTestRun(request, 'First');
    const second = controller.createTestRun(request, 'Second');
    first.failed(ok, new vscode.TestMessage('first error'), 14);
    second.passed(ok, 3);
    first.end();
    second.end();
  });
  command('fixture.startWatch', () => vscode.commands.executeCommand('vscode.startContinuousTestRun', profile, [ok]));
  command('fixture.stopWatch', () => vscode.commands.executeCommand('vscode.stopContinuousTestRun', [suite]));
  command('fixture.disableWatch', () => { profile.supportsContinuousRun = false; });
  command('fixture.moreProfiles', () => {
    const tag = new vscode.TestTag('eligible');
    ok.tags = [tag];
    controller.createRunProfile('Tagged Debug', vscode.TestRunProfileKind.Debug, () => {
      throw new Error('Watch failed to start');
    }, false, tag, true);
  });
  context.subscriptions.push(vscode.commands.registerCommand('fixture.detachedTests', () => {
    const run = controller.createTestRun(new vscode.TestRunRequest([ok]));
    run.errored(ok, new vscode.TestMessage('outside run'));
    run.end();
  }));
};
