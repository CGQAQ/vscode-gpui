const vscode = require('vscode');
const { commands, window, Range } = vscode;

function describe(input) {
  if (input instanceof vscode.TabInputText) return ['text', input.uri.scheme, input.uri.path];
  if (input instanceof vscode.TabInputTextDiff) return ['diff', input.original.toString(), input.modified.toString()];
  if (input instanceof vscode.TabInputTextMultiDiff) return ['several', ...input.textDiffs.map(describe)];
  // Every extension gets this class, although it isn't in vscode.d.ts.
  if (input instanceof vscode.TabInputTextMerge) return ['merge', ...[input.base, input.input1, input.input2, input.result].map(String)];
  if (input instanceof vscode.TabInputCustom) return ['custom', input.viewType, input.uri.fsPath];
  if (input instanceof vscode.TabInputNotebook) return ['notebook', input.notebookType, input.uri.fsPath];
  if (input instanceof vscode.TabInputWebview) return ['webview', input.viewType];
  if (input === undefined) return null;
  throw new Error('Unexpected input type');
}

exports.activate = context => {
  const group = window.tabGroups.activeTabGroup;
  const history = [];
  const changes = [];
  const identities = new WeakMap();
  let seq = 0;
  const identity = tab => {
    if (!identities.has(tab)) identities.set(tab, ++seq);
    return identities.get(tab);
  };
  const report = value => window.showInformationMessage(JSON.stringify(value));
  context.subscriptions.push(
    window.tabGroups.onDidChangeTabGroups(event => {
      for (const kind of ['opened', 'changed', 'closed']) {
        for (const group of event[kind]) changes.push([kind, group.viewColumn]);
      }
    }),
    window.onDidChangeTextEditorViewColumn(event => changes.push(['column', event.viewColumn])),
    commands.registerCommand('tabs.groups', () => report({
      changes: changes.splice(0),
      active: window.tabGroups.activeTabGroup.viewColumn,
      dirty: window.tabGroups.all.map(g => g.activeTab?.isDirty ?? false),
    })),
    commands.registerCommand('tabs.closeGroup', async index =>
      report(await window.tabGroups.close(window.tabGroups.all[index], true))),
    // The pinned host declares the RPC but doesn't expose TabGroups.move.
    commands.registerCommand('tabs.move', async (...args) => {
      try {
        await globalThis.testProxy.$moveTab(...args);
        return report(window.tabGroups.all.map(group => group.tabs.map(tab => tab.label)));
      } catch (error) { return report(error.message); }
    }),
    commands.registerCommand('tabs.show', async (name, viewColumn, preserveFocus, preview, command) => {
      const uri = vscode.Uri.joinPath(vscode.workspace.workspaceFolders[0].uri, name);
      if (command) {
        const options = { viewColumn, preserveFocus, preview };
        await commands.executeCommand(command, uri, ...(command === 'vscode.openWith' ? ['default', options] : [options]));
        return report(command);
      }
      const editor = await window.showTextDocument(uri, { viewColumn, preserveFocus, preview });
      return report([editor.viewColumn, window.activeTextEditor?.viewColumn]);
    }),
    commands.registerCommand('tabs.paint', () => {
      const type = window.createTextEditorDecorationType({ backgroundColor: '#abc' });
      context.subscriptions.push(type);
      for (const editor of window.visibleTextEditors) editor.setDecorations(type, [new Range(0, 0, 0, 1)]);
    }),
    window.tabGroups.onDidChangeTabs(event => {
      for (const kind of ['opened', 'changed', 'closed']) {
        for (const tab of event[kind]) history.push([kind, identity(tab), tab.label]);
      }
    }),
    commands.registerCommand('tabs.pins', () => report(
      window.tabGroups.all.map(g => g.tabs.map(tab => [identity(tab), tab.isPinned, tab.isPreview])))),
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
