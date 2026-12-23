// What VS Code's language server for Markdown answers to the rest of the
// extension, asked of the worker with the language features.
import { Uri, workspace } from 'vscode';

export class Client {
  constructor(query) { this.query = query; }

  async resolveLinkTarget(linkText, uri) {
    const doc = await workspace.openTextDocument(uri);
    const target = await this.query(doc, 'linkTarget', { href: linkText });
    return target && { ...target, uri: Uri.parse(target.uri) };
  }
}
