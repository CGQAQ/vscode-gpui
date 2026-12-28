import { URI } from 'vs/base/common/uri.js';
import { FileChangeType, FileOperation, FileSystemProviderCapabilities as Caps } from 'vs/platform/files/common/files.js';
import { extUri, extUriIgnorePathCase } from 'vs/base/common/resources.js';
import { posix } from 'node:path';
import { stat } from 'node:fs/promises';
import { targetColumn } from './tabs.mjs';
import { decodeText, evenLines, openEncoding } from './text-encoding.mjs';
import { Cancelled, Changed } from './save.mjs';
import { providerWatchers } from './watchers.mjs';
import { providerFiles } from './provider-files.mjs';
import { resourceOf } from './texts.mjs';
import { detectMode } from './modes.mjs';

// Native provider tabs have separate IDs and never enter the local-file map,
// even when a URI's path is identical to an open file's absolute path.
function validate(text) {
  if (typeof text !== 'string') throw new Error('No content for virtual document');
  if (Buffer.byteLength(text) > 16 * 1024 * 1024) throw new Error('Virtual document exceeds 16 MiB');
  if (!text.isWellFormed() || text.includes('\0')) throw new Error('Expected a text document');
  return text;
}

export function createVirtualDocuments({ ext, activate, change, modelChanges, send, request, disk, invalidate, labels, encodingOf, joinSave,
  configuration, languages, activateLanguage, activeLanguage, saveAsPrompt, compared, schemaText }) {
  const providers = new Map();
  const fileSystems = new Map();
  const documents = new Map();
  const files = providerFiles(ext, encodingOf);
  let model = 0;
  let untitled = 0;
  const nativeDrafts = new Set();
  let resolveDebugSource;
  const listeners = new Set();
  const lookup = (map, scheme) => [...map].find(([, value]) => value === scheme)?.[0];
  const handleFor = scheme => lookup(fileSystems, scheme);
  const watchers = providerWatchers({ ext, activate, handleFor, capabilities: files.capabilities });
  const pathsOf = ({ scheme }) => files.capabilities.get(handleFor(scheme)) & Caps.PathCaseSensitive ? extUri : extUriIgnorePathCase;

  async function read(uri, bytes = false) {
    if (uri.scheme === 'untitled') return documents.get(uri.toString())?.text;
    if (uri.scheme === 'debug') {
      await open(uri);
      const doc = documents.get(uri.toString());
      if (!doc || doc.expired) throw new Error('Debug source is no longer available');
      return bytes ? Buffer.from(doc.text) : doc.text;
    }
    if (uri.scheme === 'vscode' && uri.authority === 'schemas') return schemaText(uri.path.slice(1));
    await ensureProvider(uri);
    // The newest one comes first. One that doesn't know the text passes it on.
    const handles = [...providers].filter(([, scheme]) => scheme === uri.scheme).map(([handle]) => handle).reverse();
    for (const handle of handles) {
      const text = await ext.ExtHostDocumentContentProviders.$provideTextDocumentContent(handle, uri);
      if (typeof text === 'string') return text;
    }
    if (handles.length) return;
    const fs = lookup(fileSystems, uri.scheme);
    if (fs !== undefined) {
      const value = await ext.ExtHostFileSystem.$readFile(fs, uri);
      if (bytes) return value.buffer;
      if (value.byteLength > 16 * 1024 * 1024) throw new Error('Virtual document exceeds 16 MiB');
      return decodeText(value.buffer).text;
    }
    // Nobody provides the scheme, but a comparison has the text.
    return compared.get(uri.toString())?.text;
  }

  async function ensureProvider(uri) {
    if (lookup(providers, uri.scheme) === undefined && lookup(fileSystems, uri.scheme) === undefined) {
      await activate('onFileSystem:' + uri.scheme);
    }
  }

  // Untitled models live in memory until shown. Never route their paths
  // through file-system providers.
  function syncDraftNames(tabs) {
    nativeDrafts.clear();
    for (const tab of tabs) {
      if (tab.kind === 'text' && (!tab.path || tab.path.startsWith('untitled:'))) nativeDrafts.add(tab.title);
    }
  }

  async function createDraft(options = {}, uri) {
    const associated = !!uri;
    if (associated) {
      if (!uri.path || nativeDrafts.has(uri.path)) throw new Error('Invalid or occupied untitled path');
      const exists = !uri.authority && await stat(uri.fsPath).catch(error => {
        if (error.code !== 'ENOENT') throw error;
      });
      if (exists) throw new Error('A file already exists at this path');
      if (documents.has(uri.toString())) return uri;
    } else {
      do {
        uri = URI.from({ scheme: 'untitled', path: 'Untitled-' + ++untitled });
      } while (documents.has(uri.toString()) || nativeDrafts.has(uri.path));
      send({ type: 'reserveUntitled', number: untitled });
    }
    const content = validate(options.content ?? '');
    const settings = configuration.defaults.merge(configuration.userLocal, configuration.workspace);
    const usual = settings.getValue('files.defaultLanguage');
    const mode = options.language || detectMode(uri.path, content) || (associated ? undefined
      : usual === '${activeEditorLanguage}' ? activeLanguage() : usual);
    const languageId = languages.has(mode) ? mode : 'plaintext';
    const scoped = settings.override(languageId);
    const encoding = openEncoding(options.encoding) ?? openEncoding(scoped.getValue('files.encoding')) ?? 'utf8';
    const eol = scoped.getValue('files.eol');
    const { text, crlf } = evenLines(content, eol === '\r\n' || (eol !== '\n' && process.platform === 'win32'));
    validate(text);
    const draft = { associated, encoding, path: associated ? uri.fsPath : undefined };
    await add({ uri, text, crlf, languageId, draft, writable: true, dirty: associated || !!text });
    // Code OSS explicitly signals dirty on creation, including empty drafts.
    await ext.ExtHostDocuments.$acceptDirtyStateChanged(uri, true);
    activateLanguage(languageId);
    return uri;
  }

  // The first spelling stays if a file system doesn't tell upper and lower case apart.
  function spelled(uri) {
    if (documents.has(uri.toString()) || handleFor(uri.scheme) === undefined) return uri;
    const paths = pathsOf(uri);
    return [...documents.values()].find(doc => doc.file && paths.isEqual(doc.uri, uri))?.uri ?? uri;
  }

  async function open(resource, options) {
    const uri = spelled(URI.revive(resource));
    const existing = documents.get(uri.toString());
    if (uri.scheme === 'untitled') {
      if (existing?.draft) await recode(existing, openEncoding(options?.encoding));
      return existing ? uri : createDraft(options, uri);
    }
    if (uri.scheme === 'debug') {
      if (existing?.debug && !existing.expired) return uri;
      if (existing || !resolveDebugSource) throw new Error('Debug source is no longer available');
      const { text, ...metadata } = await resolveDebugSource(uri);
      return adopt(uri, text, false, undefined, metadata);
    }
    if (existing && !existing.diffOnly) {
      if (existing.file && options?.encoding) await recode(existing, await encodingOf(uri, options.encoding));
      return uri;
    }
    await ensureProvider(uri);
    const handle = lookup(fileSystems, uri.scheme);
    if (handle === undefined || lookup(providers, uri.scheme) !== undefined) {
      return existing ? uri : adopt(uri, await read(uri));
    }
    const file = await files.load(handle, uri, options?.encoding);
    return adopt(uri, file.text, false, file);
  }

  async function recode(doc, encoding) {
    if (!encoding || encoding === (doc.draft ?? doc.file).encoding) return;
    if (doc.draft) {
      if (doc.displayed) await request({ type: 'virtualEncoding', uri: doc.uri.toString(), model: doc.model, encoding });
      doc.draft.encoding = encoding;
      return ext.ExtHostDocuments.$acceptEncodingChanged(doc.uri, encoding);
    }
    if (doc.dirty) throw new Error('Cannot re-open a dirty text document with different encoding. Save it first.');
    await refresh(doc, true, encoding);
  }

  async function add(doc) {
    const { uri, text, crlf, languageId, dirty, writable, draft, file } = doc;
    documents.set(uri.toString(), {
      version: 1, pending: 0, revision: 0, model: ++model, ...doc,
    });
    // A comparison may have shown this text to extensions before.
    const removedDocuments = compared.take(uri.toString()) && [uri];
    await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta({ removedDocuments, addedDocuments: [{
      uri, versionId: 1, lines: text.split(/\r\n|\r|\n/), EOL: crlf ? '\r\n' : '\n',
      languageId, isDirty: dirty, isReadonly: !writable, encoding: draft?.encoding ?? file?.encoding ?? 'utf8',
    }] });
    invalidate();
  }

  async function adopt(uri, source, diff = false, file, debug) {
    const { text, crlf } = evenLines(validate(source));
    if (!documents.has(uri.toString())) {
      const languageId = debug?.languageId || detectMode(uri.path, text) || 'plaintext';
      await add({ uri, text, crlf, languageId, debug, managed: diff,
        diffOnly: diff, file, writable: !!file?.writable, dirty: false });
    } else {
      const doc = documents.get(uri.toString());
      if (debug) {
        if (doc.debug?.session !== debug.session || doc.expired) throw new Error('Debug source expired');
        await update(uri, text, false);
      } else if (doc.diffOnly && file) {
        Object.assign(doc, { file, writable: file.writable, diffOnly: false });
        await ext.ExtHostDocuments.$acceptEncodingChanged(uri, file.encoding);
        await ext.ExtHostDocuments.$acceptReadonlyStateChanged(uri, !file.writable);
        await update(uri, text);
      } else if (diff && !doc.file) await update(uri, text);
    }
    return uri;
  }

  async function update(resource, text, notify = true) {
    const uri = URI.revive(resource);
    const doc = documents.get(uri.toString());
    if (!doc || doc.draft || doc.dirty || doc.saving) return;
    const revision = ++doc.revision;
    const next = evenLines(validate(text ?? await read(uri)));
    if (documents.get(uri.toString()) !== doc || doc.revision !== revision || next.text === doc.text) return;
    const delta = change(doc.text, next.text);
    Object.assign(doc, next);
    doc.version++;
    invalidate();
    await ext.ExtHostDocuments.$acceptModelChanged(uri, {
      versionId: doc.version, changes: [delta], eol: doc.crlf ? '\r\n' : '\n',
    }, false);
    if (notify && (doc.displayed || doc.pending)) send(snapshot(doc));
    for (const listener of listeners) listener(uri);
  }

  function displayLabel(doc) {
    const { uri } = doc;
    const formatted = !doc.draft && !doc.debug ? labels.format(uri) : undefined;
    return doc.displayLabel = {
      resourceLabel: doc.resourceLabel, ...formatted,
      title: doc.debug?.title || doc.customTitle || formatted?.title || posix.basename(uri.path) || uri.authority || uri.scheme,
    };
  }

  // A label change must not resend text, reveal a background tab or reset
  // unsaved edits. Native checks both URI and model before applying the batch.
  labels.onDidChange(({ scheme }) => {
    const changes = [];
    for (const [uri, doc] of documents) {
      if (doc.uri.scheme !== scheme || doc.debug || doc.draft || !(doc.displayed || doc.pending)) continue;
      const previous = doc.displayLabel;
      const next = displayLabel(doc);
      if (previous?.title !== next.title || previous.resourceLabel !== next.resourceLabel ||
          previous.description !== next.description) changes.push({ uri, model: doc.model, ...next });
    }
    if (changes.length) send({ type: 'virtualLabels', labels: changes });
  });

  function snapshot(doc) {
    const { uri, text, version, languageId } = doc;
    return {
      type: 'virtualDocument', uri: uri.toString(), debugSession: doc.debug?.session, draft: doc.draft, draftHistory: doc.draftHistory,
      ...displayLabel(doc),
      languageId, version, text, crlf: doc.crlf, model: doc.model, writable: doc.writable,
    };
  }

  function edit(doc, text, crlf, spans) {
    return { uri: doc.uri.toString(), version: doc.version, model: doc.model, text, crlf, spans };
  }

  // A reload is proposed to GPUI first. A keystroke racing readFile must
  // neither replace the buffer nor silently move its saved baseline.
  async function refresh(doc, force = false, encoding = doc.file.requested) {
    if (doc.saving || (!force && doc.dirty)) return;
    const revision = ++doc.revision;
    const version = doc.version;
    const file = await files.load(doc.file.handle, doc.uri, encoding);
    validate(file.text);
    if (doc.revision !== revision || doc.saving || doc.version !== version ||
        documents.get(doc.uri.toString()) !== doc) return;
    if (doc.file.original.equals(file.original)) {
      if (doc.writable === file.writable && !force) return;
      file.crlf = doc.file.crlf;
    }
    if (!doc.displayed && !doc.pending) {
      Object.assign(doc, { file, writable: file.writable });
      await ext.ExtHostDocuments.$acceptEncodingChanged(doc.uri, file.encoding);
      await ext.ExtHostDocuments.$acceptReadonlyStateChanged(doc.uri, !file.writable);
      return update(doc.uri, file.text);
    }
    (doc.reloads ??= new Map()).set(revision, file);
    try {
      await request({ type: 'workspaceEdit', changes: [], virtualChanges: [
        { ...edit(doc, file.text, file.crlf), reload: revision, writable: file.writable, force },
      ] });
    } finally {
      doc.reloads.delete(revision);
    }
  }

  async function changed({ uri, model, version, text, crlf, dirty, reload, spans }) {
    const doc = documents.get(uri);
    if (!doc || doc.model !== model || version !== doc.version + 1) return;
    const before = { text: doc.text, crlf: doc.crlf };
    if (reload != null) {
      if (!doc.reloads?.has(reload)) return;
      doc.file = doc.reloads.get(reload);
      doc.writable = doc.file.writable;
      doc.reloads.delete(reload);
      text = doc.file.text;
      crlf = doc.file.crlf;
    } else {
      if (!doc.writable) return;
      crlf ??= doc.crlf;
      if (crlf) text = text.replace(/\r?\n/g, '\r\n');
    }
    Object.assign(doc, { text, crlf, version, dirty });
    invalidate();
    if (reload != null) await ext.ExtHostDocuments.$acceptEncodingChanged(doc.uri, doc.file.encoding);
    if (reload != null) await ext.ExtHostDocuments.$acceptReadonlyStateChanged(doc.uri, !doc.writable);
    await ext.ExtHostDocuments.$acceptModelChanged(doc.uri, {
      versionId: version, changes: modelChanges(before, doc, spans), eol: crlf ? '\r\n' : '\n',
    }, dirty);
    for (const listener of listeners) listener(doc.uri);
  }

  async function write({ uri, model, version, session, reason }) {
    const result = { type: 'virtualWritten', uri, model, version, session };
    const doc = documents.get(uri);
    const current = () => doc && doc.model === model && doc.version === version && documents.get(uri) === doc;
    if (!current() || !doc.writable || doc.saving) return send({ ...result, error: 'Provider editor changed.' });
    doc.saving = true;
    try {
      // Nothing changes the text of a file that is saved without formatting.
      if (reason) {
        // Who types meanwhile saves that, too.
        const next = await joinSave({ path: uri, version, session: uri + '#' + session, reason }).catch(error => {
          if (error instanceof Changed && documents.get(uri) === doc) return doc.version;
          throw error;
        });
        if (next !== version) {
          version = next;
          if (!(await request({ type: 'virtualPrepared', uri, session, version })).ok) throw new Error('Document changed during save.');
          result.version = version;
        }
        send({ type: 'virtualWriting', uri, session });
      }
      validate(doc.text);
      await files.write(doc, current);
      if (documents.get(uri) === doc) {
        doc.dirty = doc.text !== doc.file.text || doc.crlf !== doc.file.crlf;
        await ext.ExtHostDocuments.$acceptModelSaved(doc.uri);
        if (doc.dirty) await ext.ExtHostDocuments.$acceptDirtyStateChanged(doc.uri, true);
      }
    } catch (error) {
      if (error instanceof Cancelled) result.cancelled = true;
      result.error = String(error?.message ?? error);
    } finally {
      doc.saving = false;
      send(result);
    }
  }

  async function save(doc, force) {
    if (doc?.draft) return !!await saveDraft(doc);
    if (!doc?.writable || !doc.displayed || doc.saving) return false;
    return (!doc.dirty && !force) || (await request({
      type: 'virtualSaveRequest', uri: doc.uri.toString(), model: doc.model, version: doc.version,
    })).ok;
  }

  async function saveDraft(doc, elsewhere) {
    if (!doc?.draft || doc.saving || doc.pending || documents.get(doc.uri.toString()) !== doc) return;
    doc.saving = true;
    try {
      // Let the user see and retain the exact draft on cancellation. The
      // native picker validates its model and revision again on completion.
      if (!doc.displayed) await show(doc.uri, { pinned: true, preserveFocus: true });
      if (!doc.displayed || documents.get(doc.uri.toString()) !== doc) return;
      const result = await saveAsPrompt({
        kind: 'virtual', uri: doc.uri.toString(), model: doc.model, version: doc.version,
        path: elsewhere ? undefined : doc.draft.path,
      });
      if (result.ok && result.value?.path) return resourceOf(result.value.path);
    } finally {
      doc.saving = false;
    }
  }

  async function setLanguage(uri, languageId) {
    const doc = documents.get(uri.toString());
    if (!doc || doc.expired || !languages.has(languageId)) throw new Error('Unknown document or language');
    if (doc.languageId === languageId) return;
    doc.languageId = languageId;
    invalidate();
    if (doc.displayed || doc.pending) send(snapshot(doc));
    await ext.ExtHostDocuments.$acceptModelLanguageChanged(doc.uri, languageId);
    activateLanguage(languageId);
  }

  // A workspace edit can target both visible resources and models which
  // have never been shown. Keep the latter stable across native validation
  // and publish them only after the native transaction succeeds.
  async function applyDrafts(changes, commit) {
    const drafts = changes.map(change => documents.get(change.uri));
    if (drafts.some((doc, i) => !doc?.draft || doc.applying || doc.displayed || doc.pending ||
        doc.model !== changes[i].model || doc.version !== changes[i].version)) return false;
    const { promise, resolve } = Promise.withResolvers();
    for (const doc of drafts) doc.applying = promise;
    try {
      if (!await commit()) return false;
      await Promise.all(changes.map(async (item, i) => {
        const doc = drafts[i];
        const steps = item.steps ?? [{ text: item.text, crlf: item.crlf ?? doc.crlf, spans: item.spans, undoStopBefore: true, undoStopAfter: true }];
        if (item.steps || doc.draftHistory) {
          // A background model has no editor undo stack yet. Supply the
          // grouped replacements once, on its first native presentation.
          const seed = doc.draftHistory ??= { text: doc.text, crlf: doc.crlf, steps: [] };
          for (const step of steps) {
            seed.steps.push(step);
            doc.historyBytes = (doc.historyBytes ?? 0) + Buffer.byteLength(step.text);
            while (doc.historyBytes > 64 * 1024 * 1024 || seed.steps.length > 1000) {
              const previous = seed.steps.shift();
              doc.historyBytes -= Buffer.byteLength(previous.text);
              seed.text = previous.text;
              seed.crlf = previous.crlf;
            }
          }
        }
        for (const { text, crlf, spans } of steps) {
          await changed({ uri: item.uri, model: item.model, version: doc.version + 1, text, crlf, spans,
            dirty: doc.draft.associated || !!text });
        }
      }));
      return true;
    } finally {
      for (const doc of drafts) delete doc.applying;
      resolve();
    }
  }

  async function revert({ uri, model, version }) {
    const doc = documents.get(uri);
    if (doc?.model === model && doc.version === version && doc.file) await refresh(doc, true);
  }

  const below = uri => [...documents.values()].filter(doc => doc.file && doc.uri.scheme === uri.scheme
    && pathsOf(uri).isEqualOrParent(doc.uri, uri));

  async function moved(doc, uri) {
    const key = doc.uri.toString();
    if (uri.toString() === key) return;
    if (!doc.displayed) return doc.retained || doc.pending ? undefined : release(key, doc);
    const { text, crlf, dirty } = doc, file = await files.load(doc.file.handle, uri, doc.file.requested);
    await add({ uri, text, crlf, dirty, file, writable: file.writable, languageId: detectMode(uri.path, text) || 'plaintext' });
    const next = documents.get(uri.toString());
    next.pending++;
    try {
      const { ok } = await request({ type: 'virtualMove', uri: key, model: doc.model, version: doc.version,
        to: { uri: uri.toString(), model: next.model, ...displayLabel(next) }, languageId: next.languageId, writable: next.writable });
      next.managed = true;
      if (!ok) throw new Error('The editor of ' + key + ' is busy');
    } finally {
      next.pending--;
      if (next.managed && !next.displayed && !next.retained) await release(uri.toString(), next);
    }
  }

  // Editors go along with files that move, and close with those that are gone.
  async function follow({ operation, resource, target }) {
    if (operation === FileOperation.MOVE) {
      const paths = pathsOf(resource);
      for (const doc of below(resource)) {
        const rest = paths.relativePath(resource, doc.uri);
        await moved(doc, rest ? paths.joinPath(target.resource, rest) : target.resource);
      }
    } else if (operation === FileOperation.DELETE) {
      for (const doc of below(resource)) {
        const key = doc.uri.toString();
        if (!doc.displayed) { if (!doc.retained && !doc.pending) await release(key, doc); }
        // Text that nobody agreed to lose stays in its editor.
        else if (!doc.dirty || doc.lost) await request({ type: 'virtualMove', uri: key, model: doc.model, version: doc.version });
      }
    } else {
      const doc = documents.get((target?.resource ?? resource).toString());
      if (doc?.file && (!doc.dirty || doc.lost)) await refresh(doc, !!doc.lost);
    }
  }
  disk.onDidRun(follow);

  /** Shows a text that an edit is about to change, behind the active editor. */
  async function present(uri) {
    await open(uri);
    const doc = documents.get(spelled(uri).toString());
    if (doc?.writable && !doc.displayed && !doc.draft) await show(doc.uri, { background: true, pinned: true, preserveFocus: true });
    return doc;
  }

  async function showDebugSource({ uri, text, languageId, title, session, context, line, column, current, preserveFocus }) {
    const debug = { session, languageId, title };
    await adopt(uri, text, false, undefined, debug);
    const key = uri.toString();
    const doc = documents.get(key);
    if (!doc || doc.expired) return;
    if (!current()) {
      if (doc.debug === debug && !doc.pending && !doc.retained) await release(key, doc);
      return;
    }
    const selection = line == null ? undefined
      : { startLineNumber: line, startColumn: column, endLineNumber: line, endColumn: column };
    return show(uri, { selection, pinned: true, preserveFocus }, title, context);
  }

  async function endDebugSession(session, onlyUri) {
    for (const [key, doc] of documents) {
      if (doc.debug?.session !== session || (onlyUri && key !== onlyUri)) continue;
      // Native removes only this session's source tabs. Keep existing editor
      // identities alive until the matching tab snapshot removes them.
      doc.expired = doc.managed = true;
      invalidate();
      if (!doc.pending && !doc.retained) await release(key, doc);
    }
  }

  async function show(resource, options, label, debugContext) {
    const [column, opts] = Array.isArray(options) ? options : [options?.position, options];
    const uri = await open(resource);
    const key = uri.toString();
    const doc = documents.get(key);
    if (!doc) throw new Error('Document closed while opening');
    while (doc.applying) await doc.applying;
    doc.pending++;
    try {
      const previous = doc.customTitle;
      if (typeof label === 'string' && label.trim()) doc.customTitle = label;
      const event = snapshot(doc);
      const range = opts?.selection;
      if (range) {
        event.anchor = { line: range.startLineNumber - 1, character: range.startColumn - 1 };
        event.activePosition = { line: range.endLineNumber - 1, character: range.endColumn - 1 };
      }
      const reply = await request({
        ...event, debugContext, column: targetColumn(column), preserveFocus: !!opts?.preserveFocus, background: opts?.background,
        preview: typeof opts?.pinned === 'boolean' ? !opts.pinned : undefined,
      });
      if (!reply.ok) {
        doc.customTitle = previous;
        if (doc.debug) doc.managed = true;
        throw new Error('Could not open virtual editor');
      }
      return 'virtual:' + key;
    } finally {
      doc.pending--;
      if (doc.managed && !doc.pending && !doc.retained) await release(key, doc);
    }
  }

  // A text that the editor itself has. No extension provides its scheme.
  async function showText({ uri, text, title, resourceLabel, languageId }) {
    const resource = URI.parse(uri);
    if (documents.has(resource.toString())) await update(resource, text);
    else {
      await add({ uri: resource, text: validate(text), crlf: text.includes('\r\n'), languageId,
        resourceLabel, managed: true, writable: false, dirty: false });
    }
    return show(resource, undefined, title);
  }

  // The pieces of code of the editor playground. They live as long as its tab.
  async function practice(texts) {
    for (const { uri, text, languageId } of texts) {
      if (documents.has(uri)) continue;
      await add({ uri: URI.parse(uri), text: validate(text), crlf: false, languageId, writable: true, dirty: false });
      activateLanguage(languageId);
    }
    send({ type: 'playground', texts: texts.map(({ uri }) => {
      const { model, version, text } = documents.get(uri);
      return { uri, model, version, text };
    }) });
  }

  async function release(key, doc) {
    if (documents.get(key) !== doc) return;
    documents.delete(key);
    const delta = { removedDocuments: [doc.uri] };
    compared.restore(key, delta);
    invalidate();
    await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta(delta);
  }

  return {
    open, present, read, adopt, show, showText, showDebugSource, endDebugSession, edit, changed, write, save, revert,
    createDraft, syncDraftNames, practice, setLanguage, applyDrafts, saveDraft,
    watch: watchers.watch,
    unsaved: uri => below(uri).some(doc => doc.dirty),
    /** Open a text for as long as a tab names it. */
    async hold(uri) {
      const key = uri.toString(), known = documents.has(key);
      await open(uri);
      if (!known) documents.get(key).managed = true;
    },
    /** Whether nobody can write there. */
    async isFixed(uri) {
      await ensureProvider(uri);
      const handle = handleFor(uri.scheme);
      return handle === undefined || !!(files.capabilities.get(handle) & Caps.Readonly);
    },
    /** Runs `use` with the text of a file for the editor of a comparison, if somebody can write there. */
    async lend(uri, use) {
      await ensureProvider(uri);
      const handle = handleFor(uri.scheme), known = documents.get(uri.toString());
      if (handle === undefined || lookup(providers, uri.scheme) !== undefined || files.capabilities.get(handle) & Caps.Readonly) return use();
      let key;
      try {
        if (known?.file && !known.diffOnly) await refresh(known);
        key = (await open(uri)).toString();
      } catch {
        // The comparison itself says what is wrong with the text.
        return use();
      }
      const doc = documents.get(key);
      if (key !== uri.toString() || !doc?.file || !doc.writable) return use();
      if (!known) doc.managed = true;
      doc.pending++;
      try {
        while (doc.applying) await doc.applying;
        return await use({ ...snapshot(doc), encoding: doc.file.encoding });
      } finally {
        doc.pending--;
        if (doc.managed && !doc.pending && !doc.retained) await release(key, doc);
      }
    },
    /** The user agreed to lose what these editors have, until the returned function runs. */
    discard(uri) {
      const lost = below(uri);
      for (const doc of lost) doc.lost = true;
      return () => { for (const doc of lost) doc.lost = false; };
    },
    supports: scheme => lookup(providers, scheme) !== undefined || lookup(fileSystems, scheme) !== undefined,
    onChange(callback) {
      listeners.add(callback);
      return () => listeners.delete(callback);
    },
    async refreshDebugSource(uri, text) {
      const doc = documents.get(uri.toString());
      if (doc?.debug && !doc.expired) await update(uri, text);
    },
    setDebugSourceResolver(callback) { resolveDebugSource = callback; },
    get: key => documents.get(key),
    shown: () => [...documents.values()].filter(doc => doc.displayed),
    dirty: () => [...documents.values()].filter(doc => doc.displayed && !doc.draft && doc.dirty),
    dirtyDrafts: () => [...documents.values()].filter(doc => doc.draft && doc.dirty),
    async syncTabs(retained, editors) {
      for (const [key, doc] of documents) {
        doc.displayed = editors.has(key);
        if (doc.displayed) doc.draftHistory = undefined;
        doc.managed ||= doc.displayed;
        doc.retained = doc.displayed || retained.has(key);
        if (doc.managed && !doc.pending && !doc.retained) await release(key, doc);
        // Discarding a dirty editor must also retire its draft if a diff
        // keeps the same URI alive. Use the last accepted file snapshot.
        else if (!doc.displayed && !doc.pending && doc.dirty && doc.file) {
          doc.dirty = false;
          await update(doc.uri, doc.file.text);
        }
      }
    },
    services: {
      MainThreadLabelService: labels.service,
      MainThreadDocumentContentProviders: {
        $registerTextContentProvider(handle, scheme) { providers.set(handle, scheme); },
        $unregisterTextContentProvider(handle) { providers.delete(handle); },
        $onVirtualDocumentChange: update,
      },
      MainThreadFileSystem: {
        ...disk.service,
        async $registerFileSystemProvider(handle, scheme, capabilities, readonly) {
          await disk.service.$registerFileSystemProvider(handle, scheme, capabilities, readonly);
          fileSystems.set(handle, scheme);
          files.capabilities.set(handle, capabilities);
          watchers.registered(handle, scheme);
        },
        $unregisterProvider(handle) {
          watchers.unregistered(handle);
          files.capabilities.delete(handle);
          fileSystems.delete(handle);
          return disk.service.$unregisterProvider(handle);
        },
        async $onFileSystemChange(handle, events) {
          disk.service.$onFileSystemChange(handle, events);
          watchers.changed(handle, events);
          for (const { resource, type } of events) {
            if (fileSystems.get(handle) !== resource.scheme || type === FileChangeType.DELETED) continue;
            const doc = documents.get(URI.revive(resource).toString());
            if (doc?.file?.handle === handle) await refresh(doc);
            else if (!doc?.file) await update(resource);
          }
        },
      },
    },
  };
}
