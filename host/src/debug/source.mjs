// A path on a DAP Source with a positive reference is an adapter label, never
// permission to open a local file. Keep the complete Source (including opaque
// adapterData) in the host, sending only its display name and URI to GPUI.
import { posix } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { say } from '../words.mjs';
import { loadedSources } from './loaded-sources.mjs';
import { detectMode } from '../modes.mjs';
import { fileUri, isCell, isSource, keyOf } from '../texts.mjs';

/** How a debugger hears of a file that the window names. */
export function fileSource(key) {
  const uri = fileUri(key);
  return { name: posix.basename(uri.path), path: uri };
}

/**
 * The upstream bridge turns paths in some answers into URIs. What stays a text
 * is no complete path. It would be one of this computer, so with a folder of
 * another one it names nothing.
 */
export function sourcePath(path, computer) {
  if (typeof path === 'string') return computer.far ? undefined : path;
  const uri = path && URI.revive(path);
  if (!uri) return;
  const key = keyOf(uri);
  return uri.scheme === 'file' || isCell(key) || computer.has(uri) ? key : undefined;
}

/** The same if the window can open it. */
export function sourceFile(path, computer) {
  const key = sourcePath(path, computer);
  return isSource(key) ? key : undefined;
}

/** What to call a source without a name, even if it is no file. */
export function sourceName(path, computer) {
  const text = typeof path === 'string' ? path.replaceAll('\\', '/') : sourcePath(path, computer) && path.path;
  return text ? posix.basename(text) : undefined;
}

export function sourceInfo(source, session) {
  const ref = source?.sourceReference;
  if (!(ref > 0)) return;
  const path = typeof source.path === 'string' ? source.path.toWellFormed() : '';
  const name = typeof source.name === 'string' && source.name ? source.name : path;
  const title = posix.basename(name.toWellFormed().replaceAll('\\', '/')).replace(/[\x00-\x1f]/g, '') || 'Source ' + ref;
  // Match vscode.debug.asDebugSourceUri(source, session), including sources
  // without a path and identical reference numbers in different sessions.
  // A double slash without an authority is not a valid URI path.
  const encoded = path.startsWith('//') ? '' : encodeURIComponent(path);
  const uri = URI.parse('debug:' + encoded + '?session=' + session + '&ref=' + ref);
  return { uri, source, title };
}

const suffixes = new Map(Object.entries({
  js: 'javascript', mjs: 'javascript', cjs: 'javascript', jsx: 'javascriptreact',
  ts: 'typescript', mts: 'typescript', cts: 'typescript', tsx: 'typescriptreact',
  py: 'python', pyi: 'python', rs: 'rust', rb: 'ruby', sh: 'shellscript', bash: 'shellscript',
  c: 'c', cpp: 'cpp', h: 'cpp', hpp: 'cpp', cc: 'cpp', cxx: 'cpp', java: 'java', swift: 'swift',
  go: 'go', md: 'markdown', json: 'json', jsonc: 'jsonc', html: 'html', css: 'css', xml: 'xml',
  toml: 'toml', yaml: 'yaml', yml: 'yaml', sql: 'sql',
}));
const mimes = new Map(Object.entries({
  'text/javascript': 'javascript', 'application/javascript': 'javascript',
  'text/typescript': 'typescript', 'application/typescript': 'typescript',
  'text/x-python': 'python', 'text/x-java-source': 'java', 'text/x-rust': 'rust',
  'text/x-c': 'c', 'text/x-c++src': 'cpp', 'text/x-c++': 'cpp', 'text/x-go': 'go',
  'application/json': 'json', 'text/html': 'html', 'text/css': 'css', 'text/xml': 'xml',
}));

export function debugSources({ docs, send, request, extensions, folders, sessions, setting }) {
  const modes = new Map(mimes);
  function add(list) {
    for (const extension of list) for (const mode of extension.contributes?.languages ?? []) {
      if (typeof mode?.id !== 'string' || !Array.isArray(mode.mimetypes)) continue;
      for (const mime of mode.mimetypes) if (typeof mime === 'string') modes.set(mime.toLowerCase(), mode.id);
    }
  }
  add(extensions);

  async function load(session, { source, uri, title }) {
    const { sourceReference } = source;
    if (!Number.isSafeInteger(sourceReference)) throw new Error('Invalid source reference');
    const result = await session.request('source', { source, sourceReference }, 10000);
    const text = result?.content;
    if (typeof text !== 'string') throw new Error('The adapter returned no source text');
    const mime = typeof result.mimeType === 'string' && result.mimeType.split(';', 1)[0].trim().toLowerCase();
    const filename = posix.extname(title) ? title : uri.path || title;
    const languageId = modes.get(mime) ?? detectMode(filename, text) ??
      suffixes.get(posix.extname(filename).slice(1).toLowerCase()) ?? 'plaintext';
    return { text, title, languageId, session: session.id };
  }

  // Resolve only URIs issued by this session's stack or loaded source list.
  // Loaded sources remain available while the debuggee is running.
  docs.virtual.setDebugSourceResolver(async uri => {
    const session = sessions.get(new URLSearchParams(uri.query).get('session'));
    const context = session?.context;
    const stack = context && session.sourceForUri(uri.toString());
    const info = stack || session?.loaded.forUri(uri) || session?.generated.prior(session, uri)?.info;
    if (!info || session.stopping) throw new Error('Debug source is no longer available');
    const document = await load(session, info);
    const stale = stack ? context !== session.context || info !== session.sourceForUri(uri.toString())
      : info !== (session.loaded.forUri(uri) ?? session.generated.prior(session, uri)?.info);
    if (stale || session.stopping) throw new Error('Debug source changed while loading');
    session.generated.remember(session, info);
    return document;
  });

  async function revealSource(session, info, frame, valid, stopped) {
    const { uri, title } = info;
    const context = session.context;
    const current = () => context && session.context === context && session.focused() && valid();
    if (!current()) return;
    try {
      const document = await load(session, info);
      if (!current()) return;
      session.generated.remember(session, info);
      await docs.virtual.showDebugSource({
        ...document, uri, context, line: frame.line, column: frame.column, current,
        preserveFocus: stopped && setting('debug.focusEditorOnBreak') === false,
      });
    } catch (error) {
      if (!current()) return;
      const text = 'Could not load ' + title + ' from ' + session.label + ': ' + error.message;
      session.publish({ kind: 'output', text });
      send({ type: 'message', level: 'warn', text });
    }
  }

  /** Show the line of a text that a debugger named in the console. */
  async function openPrinted({ uri, line, column }) {
    const session = sessions.get(new URLSearchParams(URI.parse(uri).query).get('session'));
    const info = session?.console.source(uri);
    const fail = text => send({ type: 'message', level: 'warn', text });
    if (!info || session.stopping) return fail(say('Unable to resolve the resource without a debug session'));
    const current = () => !session.stopping;
    try {
      const document = await load(session, info);
      if (!current()) return;
      session.generated.remember(session, info);
      await docs.virtual.showDebugSource({ ...document, uri: info.uri, line, column, current });
    } catch (error) {
      if (current()) fail('Could not load ' + info.title + ' from ' + session.label + ': ' + error.message);
    }
  }

  /** Show where the function or the object behind a value is in the program. */
  async function locate(session, locationReference) {
    const fail = text => send({ type: 'message', level: 'warn', text });
    if (!session || session.stopping) return fail("No debugger available, can not send 'locations'");
    const place = session.console.place(await session.request('locations', { locationReference }) ?? {});
    if (!place) return fail('The debugger does not know this place.');
    session.publish({ kind: 'place', place });
  }

  return {
    add, revealSource, openPrinted, locate,
    createLoadedSources: session => loadedSources({ session, docs, send, request, load, sourceInfo, folders }),
  };
}
