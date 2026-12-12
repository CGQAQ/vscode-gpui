const vscode = require('vscode');

exports.activate = context => {
  const root = vscode.workspace.workspaceFolders[0].uri;
  const repo = vscode.scm.createSourceControl('fixture', 'Fixture SCM', root);
  const group = repo.createResourceGroup('changes', 'Pending');
  const empty = repo.createResourceGroup('empty', 'Empty');
  empty.hideWhenEmpty = true;
  const command = (id, fn) => context.subscriptions.push(vscode.commands.registerCommand('fixture.' + id, fn));
  const file = name => vscode.Uri.joinPath(root, name);
  const item = name => ({
    resourceUri: file(name),
    command: { command: 'fixture.inspect', title: 'Inspect', arguments: [file(name)] },
    decorations: { strikeThrough: true, faded: true, tooltip: 'Removed locally' },
  });
  const diff = { resourceUri: file('test.js'),
    command: { command: 'vscode.diff', title: 'Compare', arguments: [file('test.js'), file('test.js'), 'Fixture diff'] } };
  group.resourceStates = [item('d'), item('b'), item('f'), diff];
  repo.inputBox.placeholder = 'Describe your changes';
  repo.inputBox.value = 'Draft';
  repo.count = 9;
  repo.acceptInputCommand = { command: 'fixture.accept', title: 'Submit', arguments: [repo] };
  let lastChange;
  context.subscriptions.push(repo, repo.inputBox.onDidChange(value => { lastChange = value; }));
  command('inspect', (uri, preserveFocus) =>
    vscode.window.showInformationMessage('Inspected ' + uri.path.split('/').pop() + ' ' + preserveFocus));
  command('accept', source => {
    if (source !== repo || source.inputBox.value !== lastChange) throw new Error('Stale SCM input');
    vscode.window.showInformationMessage('Submitted ' + source.inputBox.value);
    repo.inputBox.value = '';
  });
  command('splice', () => {
    group.label = 'Updated';
    group.resourceStates = [item('a'), item('b'), item('e'), item('f')];
    empty.hideWhenEmpty = false;
    repo.inputBox.enabled = false;
  });
  command('hide', () => {
    empty.dispose();
    repo.inputBox.visible = false;
    repo.acceptInputCommand = undefined;
  });
  command('dispose', () => repo.dispose());
};
