// What VS Code's language server for Markdown answers to the rest of the
// extension, asked of the worker with the language features.
import { Uri, l10n, window, workspace } from 'vscode';

export class Client {
  constructor(features) { this.features = features; }

  async resolveLinkTarget(linkText, uri) {
    const doc = await workspace.openTextDocument(uri);
    const target = await this.features.query(doc, 'linkTarget', { href: linkText });
    return target && { ...target, uri: Uri.parse(target.uri) };
  }

  async getReferencesToFileInWorkspace(uri, token) {
    const { query, everywhere } = this.features;
    return await query(everywhere, 'fileReferences', { uri: uri.toString() }, token) ?? [];
  }

  async getEditForFileRenames(renames, token) {
    const { query, everywhere, current } = this.features;
    const found = await query(everywhere, 'renames', { renames }, token);
    if (!found) return;
    if (found.limited) {
      window.showWarningMessage(l10n.t('This workspace has too many Markdown files to check all of them for links.'));
    }
    const changes = [];
    for (const change of found.changes ?? []) if (await current(change)) changes.push(change);
    return {
      participatingRenames: found.moved,
      edit: { documentChanges: changes.map(({ uri, edits }) => ({ textDocument: { uri }, edits })) },
    };
  }

  async prepareUpdatePastedLinks(uri, ranges, token) {
    const { query, span } = this.features;
    return await query(await workspace.openTextDocument(uri), 'copied', { ranges: ranges.map(span) }, token);
  }

  async getUpdatePastedLinksEdit(uri, edits, metadata, token) {
    // Ordinary text goes on without a question to the worker.
    if (!edits.some(edit => /[\]<]/.test(edit.newText))) return;
    const { query, span } = this.features;
    return query(await workspace.openTextDocument(uri), 'pasted', {
      metadata, edits: edits.map(edit => ({ range: span(edit.range), newText: edit.newText })),
    }, token);
  }
}
