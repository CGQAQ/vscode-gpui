const vscode = require('vscode');
const { commands, window, Range } = vscode;

function describe(input) {
  if (input instanceof vscode.TabInputText) return ['text', input.uri.scheme, input.uri.path];
  if (input instanceof vscode.TabInputTextDiff) return ['diff', input.original.toString(), input.modified.toString()];
  if (input instanceof vscode.TabInputCustom) return ['custom', input.viewType, input.uri.fsPath];
  if (input instanceof vscode.TabInputNotebook) return ['notebook', input.notebookType, input.uri.fsPath];
  if (input instanceof vscode.TabInputWebview) return ['webview', input.viewType];
  if (input === undefined) return null;
  throw new Error('Unexpected input type');
}

exports.activate = context => {
  const group = window.tabGroups.activeTabGroup;
  const history = [];
  const identities = new WeakMap();
  let seq = 0;
  const identity = tab => {
    if (!identities.has(tab)) identities.set(tab, ++seq);
    return identities.get(tab);
  };
  const report = value => window.showInformationMessage(JSON.stringify(value));
  context.subscriptions.push(
    window.tabGroups.onDidChangeTabs(event => {
      for (const kind of ['opened', 'changed', 'closed']) {
        for (const tab of event[kind]) history.push([kind, identity(tab), tab.label]);
      }
    }),
    commands.registerCommand('tabs.inspect', () => report({
      active: group.activeTab?.label ?? null,
      tabs: group.tabs.map(t => [identity(t), t.label, t.isActive, t.isDirty, describe(t.input)]),
      events: history.splice(0),
    })),
    commands.registerCommand('tabs.close', async indices => {
      const target = indices ? indices.map(i => group.tabs[i]) : group;
      return report(await window.tabGroups.close(target, true));
    }),
    commands.registerCommand('tabs.reveal', kind => window.activeTextEditor.revealRange(new Range(0, 2, 1, 3), kind)),
  );
};
