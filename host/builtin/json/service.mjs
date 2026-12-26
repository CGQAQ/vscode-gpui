// Each job has a fresh schema registry. Reusing the worker amortizes module
// loading without caching stale data.
import { serve } from '../worker.mjs';
import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ClientCapabilities, CompletionItemKind, getLanguageService } from 'vscode-json-languageservice';

const kinds = Object.fromEntries(Object.entries(CompletionItemKind).map(([key, value]) => [value, key]));
const failure = (code, message) => Object.assign(new Error(message), { code });

function readSchema(url, { uri, opened }, dependencies) {
  // A share asks another computer, which then sees who you are.
  if (url.host && url.host !== URL.parse(uri)?.host) throw new Error('Schemas on other computers are not loaded');
  const file = fileURLToPath(url).replace(/^[A-Z]:/, drive => drive.toLowerCase());
  dependencies.add(file);
  const text = opened?.get(file);
  if (text !== undefined) return text;
  const info = statSync(file);
  if (!info.isFile()) throw new Error('This is not a file');
  if (info.size > 16 * 1024 * 1024) throw new Error('A schema can have up to 16 MB');
  return readFileSync(file, 'utf8');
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

// User files have no fixed place, and manifests name it with a variable.
function place(pattern, home, machine) {
  if (!/^%[A-Z_]+%/.test(pattern)) return pattern;
  if (machine && pattern.startsWith('%MACHINE_SETTINGS_HOME%')) return pattern.replace('%MACHINE_SETTINGS_HOME%', () => machine);
  // Services for JSON compare the text of a URI, and don't know all of a glob.
  const path = home?.replaceAll('\\', '/').replace(/^[A-Z]:/, drive => drive.toLowerCase()).replace(/[[\]{}!*]/g, '?');
  const result = path ? pattern.replace('%APP_SETTINGS_HOME%', () => path) : '';
  return /^%[A-Z_]+%/.test(result) ? undefined : result || undefined;
}

function serviceFor(job, dependencies, wanted) {
  const { associations = [], home, machine, made, loaded } = job;
  async function schemaRequestService(uri) {
    const url = new URL(uri);
    switch (url.protocol) {
      case 'file:': return readSchema(url, job, dependencies);
      case 'untitled:': throw failure(7, 'Unable to load ' + uri);
      case 'vscode:': {
        if (url.host !== 'schemas') throw failure(6, 'Unable to load ' + uri);
        const name = url.pathname.slice(1);
        return made?.[name] ?? declaredSchema(name);
      }
    }
    const found = loaded?.get(uri);
    dependencies.add(uri);
    if (!found) wanted.add(uri);
    if (found?.text === undefined) throw failure(found?.code, found?.message ?? 'Not loaded yet');
    return found.text;
  }
  const schemas = associations.map(({ uri, fileMatch, folderUri, schema }) =>
    ({ uri, folderUri, schema, fileMatch: fileMatch?.map(pattern => place(pattern, home, machine)).filter(Boolean) }));
  const service = getLanguageService({
    clientCapabilities: ClientCapabilities.LATEST, schemaRequestService,
    workspaceContext: { resolveRelativePath: (path, resource) => new URL(path, resource).href },
  });
  service.configure({ validate: true, schemas });
  return service;
}

serve(async (doc, job, dependencies, wanted) => {
  const { languageId, method, params, limit = 5000 } = job;
  const service = serviceFor(job, dependencies, wanted);
  if (method === 'format') return service.format(doc, params.range, params.options);
  if (method === 'fold') return service.getFoldingRanges(doc, { rangeLimit: limit + 1 });
  if (method === 'sort') return service.sort(doc, params.options);
  if (method === 'selection') return service.getSelectionRanges(doc, params.positions);
  const parsed = service.parseJSONDocument(doc);
  switch (method) {
    case 'validate': {
      if (!job.text) return [];
      const relaxed = languageId === 'jsonc';
      const diagnostics = await service.doValidation(doc, parsed, {
        comments: relaxed ? 'ignore' : 'error', trailingCommas: relaxed ? 'warning' : 'error',
      });
      return diagnostics.slice(0, 1000);
    }
    case 'symbols': return service.findDocumentSymbols2(doc, parsed, { resultLimit: limit + 1 });
    case 'hover': return service.doHover(doc, params.position, parsed);
    case 'complete': {
      const list = await service.doComplete(doc, params.position, parsed);
      return list?.items.slice(0, 5000).map(item => ({ ...item, kind: kinds[item.kind] }));
    }
    case 'colors': return service.findDocumentColors(doc, parsed, { resultLimit: limit + 1 });
    case 'links': return service.findLinks(doc, parsed);
    case 'schemas': return service.getLanguageStatus(doc, parsed).schemas;
    case 'presentations': return service.getColorPresentations(doc, parsed, params.color, params.range);
  }
});
