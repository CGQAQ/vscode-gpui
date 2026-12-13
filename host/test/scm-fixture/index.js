const vscode = require('vscode');

exports.activate = context => {
  const root = vscode.workspace.workspaceFolders[0].uri;
  const repo = vscode.scm.createSourceControl('fixture', 'Fixture SCM', root);
  const group = repo.createResourceGroup('changes', 'Pending');
  const empty = repo.createResourceGroup('empty', 'Empty');
  group.contextValue = 'pending';
  empty.hideWhenEmpty = true;
  const command = (id, fn) => context.subscriptions.push(vscode.commands.registerCommand('fixture.' + id, fn));
  const file = name => vscode.Uri.joinPath(root, name);
  const item = name => ({
    resourceUri: file(name), contextValue: 'removed',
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
  const report = text => vscode.window.showInformationMessage(text);
  command('repoAction', target => {
    if (target !== repo) throw new Error('Expected original source control');
    report('SCM provider ' + target.id);
  });
  command('groupAction', target => {
    if (target !== group) throw new Error('Expected original resource group');
    report('SCM group ' + target.id);
  });
  const inspectRow = target => {
    if (!group.resourceStates.includes(target)) throw new Error('Expected original resource state');
    report('SCM resource ' + target.resourceUri.path.split('/').pop());
  };
  command('rowAction', inspectRow);
  command('nestedAction', inspectRow);
  command('lock', () => vscode.commands.executeCommand('setContext', 'fixture.locked', true));
  let finish;
  command('validate', () => {
    repo.inputBox.validateInput = async (value, cursor) => {
      if (!value) return;
      if (value === 'late') {
        report('Waiting for validation');
        await new Promise(resolve => { finish = resolve; });
      }
      return { message: new vscode.MarkdownString(value + ' at ' + cursor),
        type: vscode.SourceControlInputBoxValidationType.Warning };
    };
  });
  command('finishValidation', () => finish?.());
  command('clearValidation', () => { repo.inputBox.validateInput = undefined; });
  command('notice', () => repo.inputBox.showValidationMessage(
    'Check this change', vscode.SourceControlInputBoxValidationType.Information));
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
