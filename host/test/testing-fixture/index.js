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
  const alternate = controller.createRunProfile('Alternate', vscode.TestRunProfileKind.Run, request => {
    const run = controller.createTestRun(request, 'Alternate task');
    run.passed(ok, 3);
    run.end();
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
  const message = data => vscode.window.showInformationMessage(JSON.stringify(data));
  const defaults = [];
  for (const p of [alternate, profile]) {
    context.subscriptions.push(p.onDidChangeDefault(value => defaults.push([p.label, value])));
  }
  profile.configureHandler = () => message('configured');
  command('fixture.defaultState', () => message({ alternate: alternate.isDefault, run: profile.isDefault, defaults }));
  command('fixture.dropRun', () => profile.dispose());
  command('fixture.dropController', () => controller.dispose());
  let observer;
  command('fixture.observeTests', () => {
    observer = vscode.tests.createTestObserver();
    const labels = items => items.map(i => i.label);
    observer.onDidChangeTest(({ added, updated, removed }) => message({
      roots: labels(observer.tests), added: labels(added), updated: labels(updated), removed: labels(removed),
    }));
  });
  command('fixture.unobserveTests', () => {
    observer.dispose();
    message('released');
  });
  command('fixture.apiRun', async () => {
    const fresh = controller.createTestItem('fresh', 'Just Added', uri);
    suite.children.add(fresh);
    const transient = controller.createRunProfile('By request', vscode.TestRunProfileKind.Run, request => {
      const run = controller.createTestRun(request);
      run.started(ok);
      run.appendOutput('Excluded: ' + request.exclude.map(t => t.label).join(', ') + '\r\n',
        new vscode.Location(uri, ok.range), ok);
      run.passed(ok, 8);
      run.failed(fail, new vscode.TestMessage('API failure'), 5);
      run.end();
    });
    try {
      await vscode.tests.runTests(new vscode.TestRunRequest([suite], [fresh], transient));
    } finally { transient.dispose(); }
  });
  command('fixture.retire', all => controller.invalidateTestResults(all ? undefined : fail));
  command('fixture.retireDuringRun', () => {
    const run = controller.createTestRun(new vscode.TestRunRequest([ok]));
    run.started(ok);
    controller.invalidateTestResults(ok);
    run.passed(ok);
    run.end();
  });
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
    ok.description = 'tagged';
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
