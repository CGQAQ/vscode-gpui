import { randomUUID } from 'node:crypto';
import { realpathSync, statSync } from 'node:fs';
import { basename } from 'node:path';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { match } from 'vs/base/common/glob.js';
import { URI } from 'vs/base/common/uri.js';
import { filePath } from './documents.mjs';

const textEditor = { viewType: 'default', displayName: 'Text Editor' };
function matches(path, editor) {
  return editor.selector?.some(({ filenamePattern: pattern }) =>
    typeof pattern === 'string' && match(pattern, pattern.includes('/') ? path : basename(path), { ignoreCase: true }));
}

// CustomDocument providers own their bytes. Code - OSS retains the undo/redo
// closures and assigns opaque edit IDs. Discard unreachable IDs after branching.
function customDocument({ api, uri, viewType, id, send, editable }) {
  const history = [];
  let cursor = 0, saved = 0, revision = 0, busy = false;
  const dirty = () => cursor !== saved;
  function publish(close = false) {
    send({ type: 'customState', id, dirty: dirty(), close: close && !dirty() });
  }
  function change(edit) {
    revision++;
    // A content-only event has no replay callbacks. Previous edit IDs no
    // longer describe the current model and must not be used for undo.
    if (edit === undefined) cursor = 0;
    const discarded = history.splice(cursor);
    if (discarded.length) api.$disposeEdits(uri, viewType, discarded);
    if (saved > cursor || edit === undefined) saved = -1;
    if (edit !== undefined) {
      history.push(edit);
      cursor++;
    }
    publish();
  }
  async function run(action, close) {
    if (!editable) return false;
    if (busy) throw new Error('An editor operation is already running');
    busy = true;
    const base = revision;
    try {
      if (action === 'save') {
        await api.$onSave(uri, viewType, CancellationToken.None);
        if (revision === base) saved = cursor;
      } else if (action === 'undo' || action === 'redo') {
        const undo = action === 'undo';
        const next = cursor + (undo ? -1 : 1);
        if (next < 0 || next > history.length) return false;
        await api['$' + action](uri, viewType, history[undo ? next : cursor], saved !== next);
        if (revision === base) cursor = next;
      } else return false;
      publish(close);
      return action !== 'save' || !dirty();
    } finally {
      busy = false;
    }
  }
  return { change, run, dirty, dispose: () => api.$disposeCustomDocument(uri, viewType) };
}

export function createCustomEditors({ ext, activate, request, send, docs, panels, contributions }) {
  const api = ext.ExtHostCustomEditors;
  const providers = new Map();
  const editors = new Map(); // one editor per local path
  const opening = new Set();
  function change(resource, viewType, edit) {
    const editor = editors.get(filePath(resource));
    if (editor?.viewType === viewType) editor.model?.change(edit);
  }
  async function open({ path, viewType, pick, auto, readError, options, reopen }) {
    path = realpathSync(path);
    if (!statSync(path).isFile()) throw new Error('Expected a file');
    const matchesPath = contributions.filter(item => matches(path, item));
    const defaults = matchesPath.filter(({ priority }) =>
      !['option', 'explicit'].includes(typeof priority === 'string' ? priority : priority?.textEditor));
    if (!viewType && !pick && defaults.length === 1) viewType = defaults[0].viewType;
    if (pick || (!viewType && (defaults.length > 1 || (readError && matchesPath.length)))) {
      const choices = [...matchesPath, textEditor];
      const response = await request({
        type: 'pick', placeholder: 'Select editor for ' + basename(path),
        items: choices.map(({ displayName, viewType }, handle) => ({
          label: displayName || viewType, description: viewType, handle,
        })),
      });
      if (!response.ok) return;
      viewType = choices[response.value]?.viewType;
    }
    if (!viewType && auto) {
      if (readError) throw new Error(readError);
      return;
    }
    const current = editors.get(path);
    if (current && (!viewType || current.viewType === viewType)) return panels.reveal(current.id);
    if (current?.model?.dirty()) throw new Error('Save or discard changes before switching editors');
    const uri = URI.file(path);
    if (!viewType || viewType === 'default') {
      const [position, opts] = Array.isArray(options) ? options : [undefined, options];
      return docs.open(uri, true, { ...opts, position, background: opts?.inactive });
    }
    if (opening.has(path)) return;
    opening.add(path);
    const id = randomUUID();
    const source = new CancellationTokenSource();
    try {
      await activate('onCustomEditor:' + viewType);
      const provider = providers.get(viewType);
      if (!provider) throw new Error('No custom editor registered for ' + viewType);
      if (auto && !readError && !docs.has(path)) return;
      if (provider.binary && docs.isDirty(path)) throw new Error('Save changes before switching to a binary editor');
      if (!provider.binary) await docs.open(uri);
      if (current) await panels.dispose(current.id, true);
      const entry = { viewType, id, path };
      if (provider.binary) {
        const { editable } = await api.$createCustomDocument(uri, viewType, undefined, undefined, source.token);
        entry.model = customDocument({ api, uri, viewType, id, send, editable });
      }
      editors.set(path, entry);
      const title = basename(path);
      panels.create(id, {
        title, viewType, options: {}, custom: { path, binary: provider.binary, auto: !!auto, reopen },
        dirty: entry.model?.dirty,
        dispose() {
          source.dispose(true);
          if (editors.get(path) === entry) editors.delete(path);
          return entry.model?.dispose();
        },
      });
      try {
        await api.$resolveCustomEditor(uri, id, viewType, {
          title, contentOptions: {}, options: provider.options, active: true,
        }, 0, source.token);
      } catch (error) {
        await panels.dispose(id, true);
        throw error;
      }
    } finally {
      opening.delete(path);
      if (editors.get(path)?.id !== id) source.dispose(true);
    }
  }

  function focused() {
    return [...editors.values()].find(editor => panels.focused() === editor.id);
  }
  return {
    open,
    focused,
    run: ({ id, action, close }) => [...editors.values()].find(editor => editor.id === id)?.model?.run(action, close),
    service: {
      $registerTextEditorProvider(_extension, viewType, options) { providers.set(viewType, { binary: false, options }); },
      $registerCustomEditorProvider(_extension, viewType, options) { providers.set(viewType, { binary: true, options }); },
      $unregisterEditorProvider(viewType) { providers.delete(viewType); },
      $onDidEdit: change,
      $onContentChange: (uri, viewType) => change(uri, viewType),
    },
  };
}
