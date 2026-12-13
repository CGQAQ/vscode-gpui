const { commands, window } = require('vscode');

exports.activate = context => {
  const respond = value => window.showInformationMessage(JSON.stringify(value));
  context.subscriptions.push(
    commands.registerCommand('test.layoutCommands', async requested => {
      const available = await commands.getCommands(true);
      if (Array.isArray(requested)) return respond(available.filter(id => requested.includes(id)).sort());
      return respond(available.filter(id => id.startsWith('workbench.action.editorLayout')
        || id === 'vscode.getEditorLayout' || id === 'vscode.setEditorLayout' || id === 'layoutEditorGroups').sort());
    }),
    commands.registerCommand('test.layout', async (id = 'vscode.getEditorLayout', ...args) => {
      try {
        const value = await commands.executeCommand(id, ...args);
        if (id !== 'vscode.getEditorLayout' && value !== undefined) throw new Error('Expected a void layout command');
        const layout = id === 'vscode.getEditorLayout' ? value : await commands.executeCommand('vscode.getEditorLayout');
        return respond({ layout, groups: window.tabGroups.all.map(group => group.tabs.map(tab => tab.label)) });
      } catch (error) {
        return respond({ error: error.message });
      }
    }),
  );
};
