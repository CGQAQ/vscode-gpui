// "Debug" above the scripts of a `package.json`.
import { dirname } from 'node:path';
import { findNodeAtLocation, parseTree } from 'jsonc-parser';
import vscode from 'vscode';

const SETTING = 'debug.javascript.codelens.npmScripts';

/** The scripts of a file with their places, and the place of the list. */
export function scriptsOf(text) {
  const node = findNodeAtLocation(parseTree(text) ?? { type: 'null', offset: 0, length: 0 }, ['scripts']);
  if (node?.type !== 'object') return;
  const all = node.children.filter(({ children: [, value] }) => value?.type === 'string');
  return { offset: node.parent.offset, all: all.map(({ children: [name] }) => ({ offset: name.offset, name: name.value })) };
}

export function lenses() {
  const changed = new vscode.EventEmitter();
  const provider = {
    onDidChangeCodeLenses: changed.event,
    async provideCodeLenses(document) {
      const shown = vscode.workspace.getConfiguration('', document).get(SETTING);
      const found = shown !== 'never' && scriptsOf(document.getText());
      if (!found?.all.length) return [];
      const folder = dirname(document.uri.fsPath), title = '$(debug-start) Debug';
      const at = offset => new vscode.Range(document.positionAt(offset), document.positionAt(offset));
      if (shown !== 'all') return [new vscode.CodeLens(at(found.offset), { title, command: 'extension.js-debug.npmScript', arguments: [folder] })];
      return found.all.map(({ offset, name }) => new vscode.CodeLens(at(offset), { title, command: 'extension.js-debug.npmScript', arguments: [folder, name] }));
    },
  };
  return [
    changed,
    vscode.workspace.onDidChangeConfiguration(event => { if (event.affectsConfiguration(SETTING)) changed.fire(); }),
    vscode.languages.registerCodeLensProvider({ language: 'json', pattern: '**/package.json', scheme: 'file' }, provider),
  ];
}
