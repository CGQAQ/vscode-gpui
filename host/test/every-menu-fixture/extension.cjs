// Adds an entry to every menu that extensions can add to. Each command tells
// what it gets.
const { commands, extensions, languages, scm, window, workspace, Range, Uri } = require('vscode');

/** The arguments of a command, with the names of what stands for something. */
function plain(value) {
  if (value instanceof Uri) return value.scheme + ':' + value.path.split('/').pop();
  if (value instanceof Range) return [value.start.line, value.start.character, value.end.line, value.end.character];
  if (value?.createResourceGroup) return { provider: value.id };
  if (Array.isArray(value)) return value.map(plain);
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([key, v]) => [key, plain(v)]));
  return value;
}

exports.activate = context => {
  const own = extensions.getExtension('test.every-menu').packageJSON.contributes.commands;
  const folder = workspace.workspaceFolders[0].uri;
  const provider = scm.createSourceControl('every', 'Every', folder);
  context.subscriptions.push(provider,
    window.registerTreeDataProvider('every.view', { getChildren: () => ['row'], getTreeItem: label => ({ label }) }),
    languages.registerInlineCompletionItemProvider({ pattern: '**/*.txt' }, { provideInlineCompletionItems: () => ({ items: [{ insertText: 'grey text' }] }) }),
    ...own.map(({ command, title }) => commands.registerCommand(command, (...args) =>
      window.showInformationMessage(JSON.stringify([title, ...plain(args)])))));
};
