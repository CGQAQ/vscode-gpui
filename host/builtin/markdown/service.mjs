import MarkdownIt from 'markdown-it';
import { createLanguageService, githubSlugifier } from 'vscode-markdown-languageservice';
import { createHash } from 'node:crypto';
import { decodeText, openEncoding } from '../../src/text-encoding.mjs';
import { TextDocument } from 'vscode-languageserver-textdocument';
import { URI } from 'vscode-uri';
import { closeSync, constants, fstatSync, openSync, opendirSync, readSync, realpathSync, statSync } from 'node:fs';
import { extname, isAbsolute, join, relative, sep } from 'node:path';
import { completions, serve } from '../worker.mjs';

const engine = new MarkdownIt({ html: true });
const parser = { slugifier: githubSlugifier, async tokenize(doc) { return engine.parse(doc.getText(), {}); } };
const subscribe = () => ({ dispose() {} });
const token = { isCancellationRequested: false, onCancellationRequested: subscribe };
const kinds = { 12: 'Value', 17: 'File', 18: 'Reference', 19: 'Folder' };
const inside = (base, path) => {
  const rel = relative(base, path);
  return rel !== '..' && !rel.startsWith('..' + sep) && !isAbsolute(rel);
};

// Each request runs on its own snapshot in the language worker. Keep other
// open documents ahead of disk and never follow links out of the workspace.
function workspaceFor(doc, job, dependencies) {
  // A link that someone clicks may lead anywhere.
  const anywhere = job.method === 'linkTarget';
  let remaining = 8 * 1024 * 1024, truncated = job.truncated, limited = job.truncated;
  const folders = [], roots = [], defaults = new Map();
  for (const {uri: s, encoding} of job.roots) {
    try {
      const folder = URI.parse(s);
      const canonical = realpathSync(folder.fsPath);
      roots.push(canonical);
      defaults.set(canonical, openEncoding(encoding));
      folders.push(folder);
    } catch { truncated = true; }
  }
  roots.sort((a,b) => b.length - a.length);
  // Keep the editor's spelling for documents and edits (for example /var
  // versus /private/var on macOS). Verify resolved disk paths separately.
  const workspacePaths = [...new Set(folders.map(folder => folder.fsPath))];
  // Moved files and symbols of the workspace belong to no document.
  const source = job.everywhere ? undefined : URI.parse(doc.uri).fsPath;
  const documents = new Map(job.everywhere ? [] : [[source, doc]]);
  for (const other of job.open) {
    documents.set(URI.parse(other.uri).fsPath, TextDocument.create(other.uri, 'markdown', other.version, other.text));
  }
  const paths = new Map();
  let all;
  function local(uri) {
    return uri.scheme === 'file' && !uri.authority && !uri.query && !uri.fsPath.startsWith(sep + sep);
  }
  function allowed(uri) {
    if (!local(uri)) return false;
    const path = uri.fsPath;
    if (documents.has(path)) {
      if (path !== source) dependencies.add(path);
      return true;
    }
    if (paths.has(path)) return paths.get(path);
    if (anywhere) return true;
    if (!workspacePaths.some(base => inside(base, path))) return false;
    if (dependencies.size < 4096) dependencies.add(path);
    try {
      const canonical = realpathSync(path);
      const valid = roots.some(base => inside(base, canonical));
      paths.set(path, valid);
      return valid;
    } catch { paths.set(path, false); return false; }
  }
  async function openMarkdownDocument(uri) {
    if (!allowed(uri)) return;
    const path = uri.fsPath;
    if (documents.has(path)) return documents.get(path);
    if (!job.extensions.includes(extname(path).slice(1).toLowerCase())) return;
    let fd;
    try {
      fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
      const file = fstatSync(fd);
      if (!file.isFile()) return;
      const canonical = realpathSync(path);
      if (!anywhere && !roots.some(base => inside(base, canonical))) { truncated = true; return; }
      const current = statSync(canonical);
      if (current.ino !== file.ino || current.dev !== file.dev) { truncated = true; return; }
      if (file.size > Math.min(remaining, 2 * 1024 * 1024) || documents.size >= 512) {
        truncated = limited = true;
        return;
      }
      remaining -= file.size;
      const bytes = Buffer.alloc(file.size);
      let offset = 0;
      while (offset < file.size) {
        const n = readSync(fd, bytes, offset, file.size - offset, offset);
        if (!n) throw new Error('Short read');
        offset += n;
      }
      const { text } = decodeText(bytes, defaults.get(roots.find(base => inside(base, canonical))));
      const loaded = TextDocument.create(uri.toString(), 'markdown', -1, text);
      loaded.digest = createHash('sha256').update(bytes).digest('hex');
      documents.set(path, loaded);
      return loaded;
    } catch { truncated = true; return; }
    finally { if (fd !== undefined) closeSync(fd); }
  }
  function entries(path, limit) {
    const items = [];
    let dir;
    try {
      dir = opendirSync(path);
      for (let entry; (entry = dir.readSync());) {
        if (entry.name.startsWith('.') || entry.name === 'node_modules' || (!entry.isDirectory() && !entry.isFile())) continue;
        if (items.length >= limit) { truncated = true; break; }
        items.push([entry.name, { isDirectory: entry.isDirectory() }]);
      }
    } catch { truncated = true; }
    finally { dir?.closeSync(); }
    return items;
  }
  return {
    workspaceFolders: folders,
    onDidChangeMarkdownDocument: subscribe, onDidCreateMarkdownDocument: subscribe, onDidDeleteMarkdownDocument: subscribe,
    hasMarkdownDocument: uri => local(uri) && documents.has(uri.fsPath),
    openMarkdownDocument, allowed,
    get truncated() { return truncated; },
    // Whether files were left out because there are too many.
    get limited() { return limited; },
    async getAllMarkdownDocuments() {
      if (all) return all;
      const queue = [...workspacePaths];
      let budget = 20000;
      for (let i = 0; i < queue.length && budget > 0; i++) {
        const folder = queue[i];
        if (!allowed(URI.file(folder))) continue;
        for (const [name, info] of entries(folder, budget)) {
          const path = join(folder, name);
          if (info.isDirectory && !['target','dist','out','build','vendor'].includes(name)) queue.push(path);
          else if (job.extensions.includes(extname(name).slice(1).toLowerCase())) await openMarkdownDocument(URI.file(path));
          --budget;
        }
      }
      if (budget <= 0) truncated = limited = true;
      return all = [...documents.values()];
    },
    async stat(uri) {
      if (!allowed(uri)) return;
      if (documents.has(uri.fsPath)) return { isDirectory: false };
      try { return { isDirectory: statSync(uri.fsPath).isDirectory() }; } catch { return; }
    },
    async readDirectory(uri) { return allowed(uri) ? entries(uri.fsPath, 2000) : []; },
  };
}

function clampRange(doc, range) {
  return { start: doc.positionAt(doc.offsetAt(range.start)), end: doc.positionAt(doc.offsetAt(range.end)) };
}
function symbol(doc, item) {
  const range = clampRange(doc, item.range);
  // The server's selection includes the entire section. Select just the
  // heading in the picker, leaving the full range for the outline tree.
  const start = range.start;
  const end = doc.positionAt(doc.offsetAt({ line: start.line, character: Number.MAX_SAFE_INTEGER }));
  return { ...item, range, selectionRange: { start, end }, children: item.children?.map(child => symbol(doc, child)) };
}

function validEdit(doc, {start, end}) {
  const valid = p => {
    if (p.line === doc.lineCount && p.character === 0) return true;
    const checked = doc.positionAt(doc.offsetAt(p));
    return p.line === checked.line && p.character === checked.character;
  };
  return valid(start) && valid(end) && doc.offsetAt(start) <= doc.offsetAt(end);
}

// Links to a moved file are right one by one. Other edits need all of their files.
async function textChanges(workspace, edit, partly = false) {
  if (!edit?.documentChanges?.length || (workspace.truncated && !partly)) return;
  const changes = [];
  for (const item of edit.documentChanges) {
    if (item.kind === 'rename') continue;
    const doc = await workspace.openMarkdownDocument(URI.parse(item.textDocument.uri));
    if (!doc || item.edits.some(e => !validEdit(doc, e.range))) {
      if (partly) continue;
      return;
    }
    changes.push({
      uri: doc.uri, version: doc.version, digest: doc.digest,
      edits: item.edits.map(e => ({ ...e, range: clampRange(doc, e.range) })),
    });
  }
  return changes;
}

async function links(service, doc, workspace) {
  const result = [];
  for (let link of (await service.getDocumentLinks(doc, token)).slice(0, 5000)) {
    if (!link.target) link = await service.resolveDocumentLink(link, token);
    if (!link?.target) continue;
    // The service has a command to show a folder. A plain address does it as well.
    const uri = link.target.startsWith('command:revealInExplorer?') ? URI.from(link.data.href.path) : URI.parse(link.target);
    if (['https', 'http', 'mailto'].includes(uri.scheme) || workspace.allowed(uri)) {
      result.push({ range: link.range, target: uri.toString(), tooltip: link.tooltip });
    }
  }
  return result;
}

serve(async (doc, job, dependencies) => {
  const { method, params, settings } = job;
  const workspace = workspaceFor(doc, job, dependencies);
  const service = createLanguageService({
    logger: { level: 0, log() {} }, parser, workspace, markdownFileExtensions: job.extensions,
    preferredMdPathExtensionStyle: settings.extensionStyle,
  });
  const pos = params?.position;
  try {
    switch (method) {
      case 'symbols': return (await service.getDocumentSymbols(doc, {}, token)).map(item => symbol(doc, item));
      case 'workspaceSymbols': return (await service.getWorkspaceSymbols(params.query, token)).slice(0, 5000);
      case 'links': return await links(service, doc, workspace);
      case 'linkTarget': {
        const target = await service.resolveLinkTarget(params.href, URI.parse(doc.uri), token);
        return target && { ...target, uri: target.uri.toString() };
      }
      case 'complete': {
        if (!settings.suggest) return [];
        const values = await service.getCompletionItems(doc, pos, {
          includeWorkspaceHeaderCompletions: settings.headerSuggestions,
        }, token);
        const items = values.map(item => item.textEdit?.replace
          ? { ...item, textEdit: { newText: item.textEdit.newText, range: item.textEdit.replace } } : item);
        return completions({ items }, doc, pos, kinds);
      }
      case 'fold': return await service.getFoldingRanges(doc, token);
      case 'selection': return await service.getSelectionRanges(doc, params.positions, token);
      case 'highlights': return await service.getDocumentHighlights(doc, pos, token);
      case 'hover': return await service.getHover(doc, pos, token);
      case 'fileReferences': return (await service.getFileReferences(URI.parse(params.uri), token)).slice(0, 5000);
      case 'renames': {
        const renames = params.renames.map(({ oldUri, newUri }) => ({ oldUri: URI.parse(oldUri), newUri: URI.parse(newUri) }));
        const found = await service.getRenameFilesInWorkspaceEdit(renames, token);
        return {
          moved: found.participatingRenames.map(({ oldUri, newUri }) => ({ oldUri: oldUri.toString(), newUri: newUri.toString() })),
          changes: await textChanges(workspace, found.edit, true), limited: workspace.limited,
        };
      }
      case 'copied': return await service.prepareUpdatePastedLinks(doc, params.ranges, token);
      case 'pasted': {
        const edits = await service.getUpdatePastedLinksEdit(doc, params.edits, params.metadata, token);
        return edits?.map(e => ({ ...e, range: clampRange(doc, e.range) }));
      }
      case 'organize': {
        const edits = await service.organizeLinkDefinitions(doc, { removeUnused: true }, token);
        return edits.map(e => ({ ...e, range: clampRange(doc, e.range) }));
      }
      case 'validate': return (await service.computeDiagnostics(doc, settings.validation, token)).slice(0, 1000);
      case 'references':
      case 'definition': {
        const result = method === 'definition' ? await service.getDefinition(doc, pos, token)
          : await service.getReferences(doc, pos, { includeDeclaration: params.includeDeclaration }, token);
        return [result].flat().filter(item => item?.uri && workspace.allowed(URI.parse(item.uri))).slice(0, 5000);
      }
      case 'prepareRename': {
        const range = (await service.prepareRename(doc, pos, token))?.range;
        return range && validEdit(doc, range) ? range : undefined;
      }
      case 'rename': {
        // The address of a link is the name of a file, which moves too.
        const edit = await service.getRenameEdit(doc, pos, params.newName, token);
        const moves = edit?.documentChanges?.filter(item => item.kind === 'rename') ?? [];
        return { changes: await textChanges(workspace, edit), moves: moves.map(({ oldUri, newUri }) => ({ oldUri, newUri })) };
      }
      case 'actions': {
        const diagnostics = settings.validates ? await service.computeDiagnostics(doc, settings.validation, token) : [];
        const only = params.only ? [params.only] : undefined;
        const actions = await service.getCodeActions(doc, params.range, { diagnostics, only }, token);
        const results = [];
        for (const { title, kind, edit, command, disabled } of actions.slice(0, 100)) {
          // The service names a new definition "def", so ask for a better name.
          const renames = command?.command === 'vscodeMarkdownLanguageservice.rename' ? command.arguments[1] : undefined;
          const changes = disabled ? undefined : await textChanges(workspace, edit);
          if (changes || disabled) results.push({ title, kind, changes, renames, disabled: disabled?.reason });
        }
        return results;
      }
    }
  } finally { service.dispose(); }
});
