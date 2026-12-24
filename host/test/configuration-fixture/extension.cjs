const { workspace, commands, window, Uri, ConfigurationTarget } = require('vscode');

const show = value => window.showInformationMessage(JSON.stringify(value, (key, item) => item === undefined ? 'undefined' : item));
const scope = at => at?.folder === undefined ? undefined
  : { uri: Uri.joinPath(workspace.workspaceFolders[at.folder].uri, 'a.ts'), languageId: at.language };

exports.activate = context => {
  const changes = [];
  context.subscriptions.push(
    workspace.onDidChangeConfiguration(event => changes.push(['launch', 'launch.configurations', 'tasks', 'conf.window', 'conf.machine']
      .filter(key => event.affectsConfiguration(key)))),
    commands.registerCommand('conf.read', (keys, at) => show({
      values: keys.map(key => workspace.getConfiguration(undefined, scope(at)).get(key)),
      changes: changes.splice(0).flat(),
    })),
    commands.registerCommand('conf.write', async (key, value, target, at, language) => {
      const config = workspace.getConfiguration(undefined, scope(at));
      try { await config.update(key, value ?? undefined, target && ConfigurationTarget[target], language); }
      catch (error) { return show({ error: error.message }); }
      show({ value: workspace.getConfiguration(undefined, scope(at)).inspect(key) });
    }),
  );
};
