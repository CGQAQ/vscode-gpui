const { commands, window, workspace, Uri } = require('vscode');

exports.activate = context => {
  const respond = value => window.showInformationMessage(JSON.stringify(value));
  const groups = () => window.tabGroups.all.map(group => group.tabs.map(tab => tab.label));
  context.subscriptions.push(
    commands.registerCommand('test.layoutCommands', async requested => {
      const available = await commands.getCommands(true);
      if (Array.isArray(requested)) return respond(available.filter(id => requested.includes(id)).sort());
      return respond(available.filter(id => id.startsWith('workbench.action.editorLayout')
        || id === 'vscode.getEditorLayout' || id === 'vscode.setEditorLayout' || id === 'layoutEditorGroups').sort());
    }),
    commands.registerCommand('test.layoutSettings', () => {
      const settings = workspace.getConfiguration('workbench.editor');
      return respond(['closeEmptyGroups', 'openSideBySideDirection', 'openPositioning'].map(key => settings.get(key)));
    }),
    commands.registerCommand('test.layoutFocus', async (id, ...args) => {
      if (id === 'preload') {
        await workspace.openTextDocument(Uri.joinPath(workspace.workspaceFolders[0].uri, 'src', 'main.rs'));
      } else if (id) await commands.executeCommand(id, ...args);
      const active = window.tabGroups.activeTabGroup;
      if (!active.isActive || (!active.tabs.length && active.activeTab !== undefined)) throw new Error('Invalid tab group focus');
      return respond({ focused: active.viewColumn, editor: window.activeTextEditor?.document.fileName ?? null, groups: groups() });
    }),
    commands.registerCommand('test.layout', async (id = 'vscode.getEditorLayout', ...args) => {
      try {
        const value = await commands.executeCommand(id, ...args);
        if (id !== 'vscode.getEditorLayout' && value !== undefined) throw new Error('Expected a void layout command');
        const layout = id === 'vscode.getEditorLayout' ? value : await commands.executeCommand('vscode.getEditorLayout');
        return respond({ layout, groups: groups() });
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
  );
};
