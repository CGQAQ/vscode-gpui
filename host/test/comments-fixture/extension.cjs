const v = require('vscode');

exports.activate = context => {
  const registrations = [];
  context.subscriptions.push(v.commands.registerCommand('test.comments', async (action, arg) => {
    const editor = v.window.activeTextEditor;
    const doc = editor.document;
    if (action === 'register' || action === 'brackets') {
      const item = v.languages.setLanguageConfiguration(doc.languageId,
        action === 'brackets' ? { brackets: arg } : { comments: arg });
      registrations.push(item);
      context.subscriptions.push(item);
    } else if (action === 'dispose') {
      registrations[arg].dispose();
    } else if (action === 'snippet') {
      await editor.insertSnippet(new v.SnippetString('$LINE_COMMENT $BLOCK_COMMENT_START $BLOCK_COMMENT_END'));
    } else if (action === 'commands') {
      const available = await v.commands.getCommands();
      return v.window.showInformationMessage(JSON.stringify(available.filter(id => arg.includes(id))));
    } else {
      await v.commands.executeCommand(action, arg);
    }
    await v.window.showInformationMessage(JSON.stringify({
      text: doc.getText(), version: doc.version, languageId: doc.languageId,
      selected: editor.selections.map(s => doc.getText(s)),
    }));
  }));
};
