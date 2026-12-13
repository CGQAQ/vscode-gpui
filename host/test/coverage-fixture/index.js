const vscode = require('vscode');

exports.activate = context => {
  const ctrl = vscode.tests.createTestController('coverage-fixture', 'Coverage tests');
  context.subscriptions.push(ctrl);
  const folder = vscode.workspace.workspaceFolders[0].uri;
  const file = vscode.Uri.joinPath(folder, 'test.js');
  const another = vscode.Uri.joinPath(folder, 'other.js');
  const item = ctrl.createTestItem('sample', 'Exercises both files', file);
  ctrl.items.add(item);
  const suite = ctrl.createTestItem('detail', 'Codec', file);
  ctrl.items.add(suite);
  const test = (id, name) => {
    const child = ctrl.createTestItem(id, name, file);
    suite.children.add(child);
    return child;
  };
  const pending = test('pending', 'Delayed response');
  const precise = test('precise', 'Single file');
  const obsolete = test('obsolete', 'Replaced report');
  const report = (uri, covered = 1, tests = []) => new vscode.FileCoverage(
    uri, new vscode.TestCoverageCount(covered, 3), undefined, undefined, tests);
  const notify = value => vscode.window.showInformationMessage(JSON.stringify(value));
  ctrl.createRunProfile('Normal', vscode.TestRunProfileKind.Run, request => {
    const run = ctrl.createTestRun(request);
    run.passed(item);
    run.end();
  }, true);

  const tasks = new WeakMap();
  const profile = ctrl.createRunProfile('Measure', vscode.TestRunProfileKind.Coverage, request => {
    const run = ctrl.createTestRun(request, 'Unit');
    run.passed(item);
    run.addCoverage(report(file, 1, [obsolete]));
    const latest = report(file, 2, [item, pending, precise, item]);
    run.addCoverage(latest);
    run.addCoverage(report(another, 1, [item]));
    run.addCoverage(report(vscode.Uri.parse('example:/synthetic')));
    tasks.set(run, latest);
    run.end();
    const second = ctrl.createTestRun(request, 'Integration');
    const same = report(file, 0);
    second.addCoverage(same);
    tasks.set(second, same);
    second.end();
  }, true);
  let mode;
  profile.loadDetailedCoverageForTest = async (run, coverage, selected, token) => {
    if (mode === 'error') throw new Error('Fixture failure');
    if (mode === 'empty') return [];
    if (coverage.uri.toString() === another.toString() && selected === item) {
      return [new vscode.StatementCoverage(6, new vscode.Position(0, 0))];
    }
    if (tasks.get(run) !== coverage) throw new Error('Wrong task or replaced report');
    if (selected === pending) {
      return new Promise(resolve => {
        token.onCancellationRequested(() => {
          notify({ testCancelled: true });
          resolve([new vscode.StatementCoverage(99, new vscode.Position(1, 0))]);
        });
        notify({ testWaiting: true });
      });
    }
    if (selected === precise) return [new vscode.StatementCoverage(3, new vscode.Range(0, 2, 0, 6)),
      new vscode.StatementCoverage(false, new vscode.Range(1, 0, 1, 6))];
    if (selected === item) return [new vscode.StatementCoverage(4, new vscode.Position(2, 0))];
    throw new Error('Incorrect test identity');
  };
  profile.loadDetailedCoverage = (run, coverage, token) => {
    if (mode === 'error') throw new Error('Fixture failure');
    if (mode === 'empty') return [];
    if (coverage.uri.toString() === another.toString()) {
      return new Promise(resolve => {
        token.onCancellationRequested(() => {
          notify({ cancelled: true });
          // Even if a provider replies late, it cannot repaint the old file.
          resolve([new vscode.StatementCoverage(33, new vscode.Position(0, 0))]);
        });
        notify({ waiting: true });
      });
    }
    if (tasks.get(run) !== coverage) throw new Error('Wrong task or replaced report');
    if (!coverage.statementCoverage.covered) return [new vscode.StatementCoverage(false, new vscode.Position(1, 0))];
    return [
      new vscode.StatementCoverage(7, new vscode.Range(0, 2, 0, 6)),
      new vscode.StatementCoverage(false, new vscode.Position(1, 0)),
      new vscode.StatementCoverage(true, new vscode.Range(2, 0, 3, 0),
        [new vscode.BranchCoverage(false, new vscode.Position(2, 1))]),
      new vscode.DeclarationCoverage('example', 2, new vscode.Position(3, 0)),
    ];
  };
  for (const [command, handler] of [
    ['fixture.reparentCoveredTest', () => {
      suite.children.delete(precise.id);
      ctrl.items.add(precise);
      notify({ reparented: true });
    }],
    ['fixture.coverageBarrier', () => notify({ barrier: true })],
    ['fixture.emptyCoverage', () => { mode = 'empty'; notify({ mode }); }],
    ['fixture.failCoverage', () => { mode = 'error'; notify({ mode }); }],
    ['fixture.disposeCoverageProfile', () => profile.dispose()],
    ['fixture.disposeCoverageController', () => ctrl.dispose()],
  ]) context.subscriptions.push(vscode.commands.registerCommand(command, handler));
};
