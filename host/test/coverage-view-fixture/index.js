// Coverage of a small project: folders, functions inside each other,
// branches, a file whose details can't be read, and one without functions.
const vscode = require('vscode');

const range = (...at) => new vscode.Range(...at);
const at = (...where) => new vscode.Position(...where);
const statement = (count, where, branches) => new vscode.StatementCoverage(count, where, branches);
const declared = (name, count, where) => new vscode.DeclarationCoverage(name, count, where);

const files = {
  'src/divide.js': {
    counts: [[4, 6], [1, 2], [2, 3]],
    details: () => [
      declared('divide', 3, range(0, 0, 6, 1)),
      statement(3, range(1, 2, 3, 3), [new vscode.BranchCoverage(0), new vscode.BranchCoverage(3)]),
      statement(0, range(2, 4, 2, 40)),
      declared('round', 3, range(4, 16, 4, 42)),
      statement(3, range(4, 2, 4, 43)),
      statement(3, range(4, 25, 4, 42)),
      statement(3, range(5, 2, 5, 22)),
      declared('half', 0, range(8, 0, 10, 1)),
      statement(0, range(9, 2, 9, 22)),
    ],
  },
  'src/text/trim.js': {
    counts: [[1, 1], undefined, [1, 1]],
    details: () => [declared('trim', true, at(0, 13)), statement(1, at(0, 0))],
  },
  'src/text/words.js': {
    counts: [[1, 4], [0, 0], [0, 2]],
    details: () => { throw new Error('Unreadable'); },
  },
  'lib/old/index.js': { counts: [[0, 2]], details: () => [statement(false, at(0, 0)), statement(false, at(1, 0))] },
};

exports.activate = context => {
  const ctrl = vscode.tests.createTestController('coverage-view-fixture', 'Library tests');
  context.subscriptions.push(ctrl);
  const root = vscode.workspace.workspaceFolders[0].uri;
  const add = (id, label) => {
    const item = ctrl.createTestItem(id, label, vscode.Uri.joinPath(root, 'src/divide.js'));
    ctrl.items.add(item);
    return item;
  };
  const divides = add('divides', 'divides numbers');
  const trims = add('trims', 'trims text');
  const tests = { 'src/divide.js': [divides], 'src/text/trim.js': [trims], 'src/text/words.js': [trims] };
  const count = pair => pair && new vscode.TestCoverageCount(...pair);
  const run = request => {
    const run = ctrl.createTestRun(request, 'Library');
    for (const item of [divides, trims]) run.passed(item, 3);
    return run;
  };
  ctrl.createRunProfile('Run', vscode.TestRunProfileKind.Run, request => run(request).end(), true);
  const profile = ctrl.createRunProfile('Coverage', vscode.TestRunProfileKind.Coverage, request => {
    const measured = run(request);
    for (const [path, { counts }] of Object.entries(files)) {
      const [statements, branches, functions] = counts.map(count);
      measured.addCoverage(new vscode.FileCoverage(vscode.Uri.joinPath(root, path), statements, branches, functions, tests[path]));
    }
    measured.end();
  }, true);
  const details = coverage => files[vscode.workspace.asRelativePath(coverage.uri, false)].details();
  profile.loadDetailedCoverage = async (_run, coverage) => details(coverage);
  profile.loadDetailedCoverageForTest = async (_run, coverage) => details(coverage);
};
