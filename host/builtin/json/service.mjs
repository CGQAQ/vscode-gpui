// Each job has a fresh schema registry and workspace boundary. Reusing the
// worker amortizes module loading without caching stale or cross-folder data.
import { serve } from '../worker.mjs';
import { constants, closeSync, fstatSync, lstatSync, openSync, readFileSync, readSync, statSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { ClientCapabilities, CompletionItemKind, getLanguageService } from 'vscode-json-languageservice';

const kinds = Object.fromEntries(Object.entries(CompletionItemKind).map(([key, value]) => [value, key]));
const limit = 512 * 1024;
const within = (root, file) => {
  const local = relative(root, file);
  return local !== '..' && !local.startsWith('..' + sep) && !isAbsolute(local);
};

function readSchema(file, root, opened) {
  // Inspect each component before descending. Never follow a symlink to a
  // different folder, read a device/pipe, or stat an arbitrary absolute path.
  let current = root;
  for (const component of relative(root, file).split(sep)) {
    current = join(current, component);
    const info = lstatSync(current, { throwIfNoEntry: false });
    if (info?.isSymbolicLink()) throw new Error('Schema symlinks are disabled.');
    if (current === file && info && (!info.isFile() || info.nlink !== 1)) {
      throw new Error('Expected a regular schema file.');
    }
  }
  if (opened.has(file)) {
    const buffer = opened.get(file);
    if (buffer == null) throw new Error('Open schema exceeds the memory limit.');
    return buffer;
  }
  const fd = openSync(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    if (!stat.isFile() || stat.nlink !== 1 || stat.size > limit) {
      throw new Error('Expected a regular JSON schema up to 512 KiB.');
    }
    const bytes = Buffer.alloc(stat.size);
    if (readSync(fd, bytes) !== stat.size) throw new Error('Incomplete schema.');
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } finally { closeSync(fd); }
}

// The build makes these from VS Code's own declarations. One that isn't there
// describes something that this editor doesn't have, and allows everything.
const declared = new Map();
function declaredSchema(name) {
  if (!declared.has(name)) {
    let text = '{}';
    try {
      if (/^[a-z-]+$/.test(name)) text = readFileSync(join(import.meta.dirname, '../../dist/schemas', name + '.json'), 'utf8');
    } catch { /* As above. */ }
    declared.set(name, text);
  }
  return declared.get(name);
}

function extensionSchema(file) {
  if (statSync(file).size > 8 * limit) throw new Error('Expected a JSON schema up to 4 MiB.');
  return readFileSync(file, 'utf8');
}

// User files have no fixed place, and manifests name it with a variable.
function place(pattern, home) {
  if (!pattern.includes('%')) return pattern;
  // Services for JSON compare the text of a URI, and don't know all of a glob.
  const path = home?.replaceAll('\\', '/').replace(/^[A-Z]:/, drive => drive.toLowerCase()).replace(/[[\]{}!*]/g, '?');
  const result = path ? pattern.replace('%APP_SETTINGS_HOME%', () => path) : '';
  return result.includes('%') ? undefined : result || undefined;
}

function schemaOptions({ root, folders, opened, schemas, contributed, home, made }, dependencies) {
  const base = root ? pathToFileURL(root + sep).href : 'gpui://json/';
  function resolveRelativePath(ref, resource) {
    return new URL(ref, resource).href;
  }
  async function schemaRequestService(uri) {
    const url = new URL(uri);
    if (url.protocol === 'vscode:' && url.host === 'schemas') {
      const name = url.pathname.slice(1);
      return made?.[name] ?? declaredSchema(name);
    }
    if (url.protocol === 'file:' && !url.host && contributed.roots.some(folder => within(folder, fileURLToPath(url)))) {
      return extensionSchema(fileURLToPath(url));
    }
    if (!root || url.protocol !== 'file:' || url.host || url.search) {
      throw new Error('Only local workspace schemas are enabled.');
    }
    const file = fileURLToPath(url);
    if (!within(root, file) || !/\.jsonc?$/i.test(file) ||
        relative(root, file).split(sep).some(part => part.includes(':') || (part.startsWith('.') && part !== '.vscode')) ||
        folders.some(folder => folder !== root && within(root, folder) && within(folder, file))) {
      throw new Error('Expected a JSON schema inside the same workspace folder.');
    }
    if (dependencies.size >= 16) throw new Error('Schema dependency limit reached.');
    dependencies.add(file);
    return readSchema(file, root, opened);
  }
  const associations = contributed.schemas.map(({ uri, fileMatch }) =>
    ({ uri, fileMatch: fileMatch.map(pattern => place(pattern, home)).filter(Boolean) })).filter(item => item.fileMatch.length);
  for (const [i, item] of schemas.entries()) {
    if (!item || !Array.isArray(item.fileMatch) || !item.fileMatch.every(s => typeof s === 'string')) continue;
    if (!item.url && !item.schema) continue;
    try {
      const url = item.url || ('inline-schema-' + i + '.json');
      const uri = resolveRelativePath(url.replace(/^\//, ''), base);
      associations.push({ uri, fileMatch: item.fileMatch, schema: item.schema });
    } catch { /* Skip a malformed association without losing syntax validation. */ }
  }
  const service = getLanguageService({
    clientCapabilities: ClientCapabilities.LATEST, schemaRequestService,
    workspaceContext: { resolveRelativePath },
  });
  service.configure({ validate: true, schemas: associations });
  return service;
}

serve(async (doc, job, dependencies) => {
  const { languageId, method, params } = job;
  const service = schemaOptions(job, dependencies);
  if (method === 'format') return service.format(doc, params.range, params.options);
  if (method === 'fold') return service.getFoldingRanges(doc, { rangeLimit: 5000 });
  if (method === 'selection') return service.getSelectionRanges(doc, params.positions);
  const parsed = service.parseJSONDocument(doc);
  switch (method) {
    case 'validate': {
      const relaxed = languageId === 'jsonc';
      const diagnostics = await service.doValidation(doc, parsed, {
        comments: relaxed ? 'ignore' : 'error', trailingCommas: relaxed ? 'ignore' : 'error',
      });
      return diagnostics.slice(0, 500);
    }
    case 'symbols': return service.findDocumentSymbols2(doc, parsed, { resultLimit: 5000 });
    case 'hover': return service.doHover(doc, params.position, parsed);
    case 'complete': {
      const list = await service.doComplete(doc, params.position, parsed);
      return list?.items.slice(0, 5000).map(item => ({ ...item, kind: kinds[item.kind] }));
    }
    case 'colors': return service.findDocumentColors(doc, parsed, { resultLimit: 1000 });
    case 'presentations': return service.getColorPresentations(doc, parsed, params.color, params.range);
  }
});
