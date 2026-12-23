// "Find File References". VS Code changes references.preferredLocation for a
// moment to show the list in its view. Here the list opens where the user has it.
import { Location, Position, ProgressLocation, Range, Uri, commands, l10n, window } from 'vscode';

export function registerFileReferences(client) {
  return commands.registerCommand('markdown.findAllFileReferences', async resource => {
    resource ??= window.activeTextEditor?.document.uri;
    if (!resource) return void window.showErrorMessage(l10n.t('Find file references failed. No resource provided.'));
    await window.withProgress({ location: ProgressLocation.Window, title: l10n.t('Finding file references') }, async (_, token) => {
      const found = await client.getReferencesToFileInWorkspace(resource, token);
      if (!found.length) {
        return void window.showInformationMessage(l10n.t("No Markdown file links to '{0}'.", resource.path.split('/').at(-1)));
      }
      const locations = found.map(({ uri, range: { start, end } }) =>
        new Location(Uri.parse(uri), new Range(start.line, start.character, end.line, end.character)));
      await commands.executeCommand('editor.action.showReferences', resource, new Position(0, 0), locations);
    });
  });
}
