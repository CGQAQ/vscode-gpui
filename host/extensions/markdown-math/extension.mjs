// Formulas in the preview of Markdown files.
import * as vscode from 'vscode';
import { formulas } from '../../src/formulas/markdown.mjs';

const get = name => vscode.workspace.getConfiguration('markdown.math', vscode.window.activeTextEditor?.document).get(name);

export function activate(context) {
  context.subscriptions.push(vscode.workspace.onDidChangeConfiguration(event => {
    if (event.affectsConfiguration('markdown.math')) vscode.commands.executeCommand('markdown.api.reloadPlugins');
  }));
  return { extendMarkdownIt: md => get('enabled') ? formulas(md, { macros: () => get('macros') ?? {} }) : md };
}
