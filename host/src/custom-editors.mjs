import { randomUUID } from 'node:crypto';
import { constants, lstatSync, realpathSync, statSync } from 'node:fs';
import { copyFile } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join } from 'node:path';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { match } from 'vs/base/common/glob.js';
import { URI } from 'vs/base/common/uri.js';
import { filePath } from './documents.mjs';
import { placement } from './panels.mjs';
import { containingFolder } from './workspace.mjs';
import { localBackup, registerBackupWriter, retireRestored } from './custom-backups.mjs';
import { createCustomNavigation } from './custom-navigation.mjs';

function fileStamp(path) {
  const info = statSync(path, { bigint: true });
  return [info.dev, info.ino, info.size, info.mtimeNs].join(':');
}

const textEditor = { viewType: 'default', displayName: 'Text Editor' };
// The text editor comes after the editors that open by default.
const rank = ({ priority }) => {
  const kind = typeof priority === 'string' ? priority : priority?.textEditor;
  return kind === 'option' ? 1 : kind === 'explicit' ? 0 : 3;
};

// Native code draws these. An extension's editor for the same files wins.
const imageEditor = 'imagePreview.previewEditor';
const nativeEditors = [
  { viewType: imageEditor, displayName: 'Image Preview',
    selector: [{ filenamePattern: '*.{jpg,jpe,jpeg,png,bmp,gif,ico,webp,avif,svg}' }] },
  { viewType: 'vscode.audioPreview', displayName: 'Audio Preview', selector: [{ filenamePattern: '*.{mp3,wav,ogg,oga}' }] },
  { viewType: 'vscode.videoPreview', displayName: 'Video Preview', selector: [{ filenamePattern: '*.{mp4,webm}' }] },
  { viewType: 'vscode.pdfPreview', displayName: 'PDF Preview', selector: [{ filenamePattern: '*.pdf' }] },
];
function matches(path, editor) {
  return editor.selector?.some(({ filenamePattern: pattern }) =>
    typeof pattern === 'string' && match(pattern, pattern.includes('/') ? path : basename(path), { ignoreCase: true }));
}

// Whether a comparison shows pictures. Must agree with the window, which
// decides the same for its own comparisons.
export function comparesImages(settings, path) {
  for (const key of ['workbench.diffEditorAssociations', 'workbench.editorAssociations']) {
    const [rule] = Object.entries(settings.getValue(key) ?? {})
      .filter(([filenamePattern, id]) => typeof id === 'string' && matches(path, { selector: [{ filenamePattern }] }))
      .sort(([a], [b]) => b.length - a.length);
    if (['default', imageEditor].includes(rule?.[1])) return rule[1] === imageEditor;
  }
  return matches(path, nativeEditors[0]);
}

// CustomDocument providers own their bytes. Code - OSS retains the undo/redo
// closures and assigns opaque edit IDs. Discard unreachable IDs after branching.
function customDocument({ api, uri, viewType, id, send, editable, recovery, request, restored, owner, storage, stamp }) {
  const path = uri.fsPath;
  let timer, writing, retireBackup, disposed = false;
  function cancel() {
    clearTimeout(timer);
    if (!writing?.commit) writing?.source.cancel();
  }
  function schedule() {
    cancel();
    if (!recovery || !editable || disposed || !dirty() || busy) return;
    // The previous checkpoint may already be durable. Wait for its reply
    // before starting a replacement that could delete it out of order.
    if (writing?.commit) {
      writing.reschedule = true;
      return;
    }
    timer = setTimeout(backup, 250);
  }
  async function backup() {
    const source = new CancellationTokenSource();
    const state = writing = { source };
    const version = revision;
    const unregister = registerBackupWriter(uri, viewType, async (backupId, local, retire) => {
      if (source.token.isCancellationRequested || disposed || version !== revision) return false;
      const draft = { path, viewType, extension: owner, backupId, stamp, local };
      if (local && !localBackup(draft, storage)) return false;
      state.commit = request({ type: 'customBackup', id, revision: version, draft });
      const { ok, value } = await state.commit;
      if (!ok && value !== 'rejected') throw new Error('Checkpoint interrupted');
      if (ok) {
        retireBackup = retire;
        recovery.set(path, draft);
        if (restored && restored.backupId !== backupId) retireRestored(restored, storage, send);
        restored = undefined;
      }
      return ok;
    });
    try {
      state.done = api.$backup(uri, viewType, source.token);
      await state.done;
    } catch {
      if (!source.token.isCancellationRequested && !disposed) {
        send({ type: 'message', level: 'warn', text: 'Cannot back up ' + basename(path) + '. Save your changes before closing.' });
      }
    } finally {
      unregister();
      if (writing === state) {
        writing = undefined;
        if (state.reschedule) schedule();
      }
      source.dispose();
    }
  }
  const history = [];
  let cursor = 0, saved = restored ? -1 : 0, revision = 0, busy = false;
  const dirty = () => cursor !== saved;
  function publish(close = false, savedAs) {
    if (!dirty()) {
      // Code - OSS handles backup deletion on save, revert and undo. Save
      // As leaves the old document intact until the new panel is attached.
      if (savedAs) retireBackup?.();
      retireBackup = undefined;
      recovery?.delete(path);
      retireRestored(restored, storage, send);
      restored = undefined;
    }
    send({ type: 'customState', id, revision, dirty: dirty(), close: close && !dirty(), savedAs });
    schedule();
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
  async function run(action, close, saveCopy) {
    if (!editable && !saveCopy) return false;
    if (busy) throw new Error('An editor operation is already running');
    busy = true;
    const base = revision;
    try {
      cancel();
      // Once a checkpoint is on the wire, finish publishing it before save
      // or undo can retire it. A slow provider still writing may be cancelled.
      if (writing?.commit) await writing.done.catch(() => {});
      if (saveCopy) {
        if (disposed || base !== revision) throw new Error('The original editor changed before Save As');
        const targetId = await saveCopy(editable, base);
        if (!disposed && revision === base && targetId) {
          saved = cursor;
          publish(true, targetId);
          return true;
        }
        send({ type: 'message', level: 'warn', text: 'Saved a copy. The original editor was not replaced.' });
        return false;
      } else if (action === 'save') {
        if (fileStamp(path) !== stamp) throw new Error('File changed on disk. The custom editor draft was kept.');
        await api.$onSave(uri, viewType, CancellationToken.None);
        stamp = fileStamp(path);
        if (revision === base) saved = cursor;
      } else if (action === 'discard') {
        await api.$revert(uri, viewType, CancellationToken.None);
        if (revision === base) saved = cursor;
      } else if (action === 'undo' || action === 'redo') {
        const undo = action === 'undo';
        const next = cursor + (undo ? -1 : 1);
        if (next < 0 || next > history.length) return false;
        await api['$' + action](uri, viewType, history[undo ? next : cursor], saved !== next);
        if (revision === base) { cursor = next; revision++; }
      } else return false;
      publish(close);
      return action !== 'save' || !dirty();
    } finally {
      busy = false;
      schedule();
    }
  }
  return { change, run, dirty, get revision() { return revision; }, dispose() {
    disposed = true;
    cancel();
    return api.$disposeCustomDocument(uri, viewType);
  } };
}

const patterns = list => list.filter(pattern => typeof pattern === 'string' && pattern);

// The window shows which editors fit a file, so it needs to know them all.
export function editorTypes(contributions, notebooks) {
  return [
    ...contributions.map(editor => ({
      id: editor.viewType, label: editor.displayName, from: editor.from, optional: rank(editor) < 3,
      include: patterns((editor.selector ?? []).map(({ filenamePattern }) => filenamePattern)),
    })),
    ...notebooks.map(({ type, displayName, selector = [] }) => ({
      id: type, label: displayName || type, notebook: true,
      include: patterns(selector.map(s => typeof s === 'string' ? s : s.filenamePattern ?? s.include ?? s.pattern)),
      exclude: patterns(selector.map(s => s.excludeFileNamePattern ?? s.exclude)),
    })),
  ].filter(editor => editor.include.length);
}

export function createCustomEditors({ ext, activate, request, send, docs, panels, contributions, folders, storage, notebooks }) {
  const api = ext.ExtHostCustomEditors;
  const navigation = createCustomNavigation({ api, docs, panels, send });
  const providers = new Map();
  const editors = new Map(); // one editor per local path
  const opening = new Set();
  let recovery;
  async function restore({ drafts }) {
    if (recovery) return;
    recovery = new Map(drafts.map(draft => [draft.path, draft]));
    for (const draft of drafts) {
      try {
        if (!containingFolder(folders, draft.path) || URI.file(realpathSync(draft.path)).fsPath !== draft.path) {
          throw new Error('Invalid recovery file');
        }
        await open({ path: draft.path, viewType: draft.viewType });
      } catch {
        send({ type: 'message', level: 'warn', text: 'Could not restore ' + basename(draft.path) +
          ' with ' + draft.extension + '. The saved draft was kept.' });
      }
    }
  }
  function change(resource, viewType, edit) {
    const editor = editors.get(filePath(resource));
    if (editor?.viewType === viewType) editor.model?.change(edit);
  }
  async function open({ path, viewType, pick, auto, wanted, toggle, shown, readError, options, reopen }) {
    path = URI.file(realpathSync(path)).fsPath;
    if (!statSync(path).isFile()) throw new Error('Expected a file');
    let restored = recovery?.get(path);
    if (restored && !viewType && !pick) viewType = restored.viewType;
    const matchesPath = contributions.filter(item => matches(path, item));
    const defaults = matchesPath.filter(({ priority }) =>
      !['option', 'explicit'].includes(typeof priority === 'string' ? priority : priority?.textEditor));
    const native = nativeEditors.filter(item => matches(path, item));
    const books = notebooks.typesOf(path);
    const known = wanted === 'default' || [...contributions, ...books].some(item => item.viewType === wanted);
    if (auto && known) viewType = wanted;
    if (auto && viewType === 'default') viewType = undefined;
    else if (!viewType && !pick && defaults.length === 1) viewType = defaults[0].viewType;
    if (!viewType && !pick && !auto && !toggle && !defaults.length && books.length) return notebooks.open(path, options);
    if (toggle) {
      shown ??= editors.get(path)?.viewType ?? (notebooks.isOpen(path) ? books[0]?.viewType : readError ? undefined : 'default');
      const all = [...[...matchesPath, ...books, ...native].map(item => [rank(item), item.viewType]), [2, 'default']];
      viewType = all.sort(([a], [b]) => b - a).find(([, id]) => id !== shown)?.[1];
      if (!viewType) return;
    }
    if (pick || (!viewType && defaults.length > 1 && wanted !== 'default')) {
      const choices = [...matchesPath, ...books, ...native, textEditor];
      if (pick && readError && choices.length === 1) return send({ type: 'noEditor', path, text: true });
      const response = await request({
        type: 'pick', placeholder: 'Select editor for ' + basename(path),
        items: choices.map(({ displayName, viewType }, handle) => ({
          label: displayName || viewType, description: viewType, handle,
        })),
      });
      if (!response.ok) return;
      viewType = choices[response.value]?.viewType;
    }
    // The workbench has only one editor for a notebook and its text.
    if (books.some(book => book.viewType === viewType)) return send({ type: 'reopenAs', path, notebook: true });
    if (viewType === 'default' && notebooks.isOpen(path)) return send({ type: 'reopenAs', path, notebook: false });
    // Native code shows what is wrong with a file that is no text, or the
    // text that can be made of it.
    if (readError && viewType === 'default') return send({ type: 'noEditor', path, text: true });
    if (!viewType && auto) {
      if (readError) send({ type: 'noEditor', path });
      return;
    }
    const [position, opts] = Array.isArray(options) ? options : [options?.position, options];
    const showOptions = { viewColumn: position, preserveFocus: opts?.preserveFocus };
    const target = placement(showOptions);
    const current = editors.get(path);
    if (current && (!viewType || current.viewType === viewType)) return panels.reveal(current.id, showOptions);
    if (current?.model?.dirty()) throw new Error('Save or discard changes before switching editors');
    if (nativeEditors.some(item => item.viewType === viewType)) return send({ type: 'noEditor', path, view: viewType });
    const uri = URI.file(path);
    if (!viewType || viewType === 'default') {
      const shown = { ...opts, position, background: opts?.inactive };
      if (opts?.selection && !opts.inactive) return await docs.showTextDocument(uri, shown) ?? path;
      return docs.open(uri, true, { ...shown, any: !viewType });
    }
    if (opening.has(path)) return;
    opening.add(path);
    const id = randomUUID();
    const source = new CancellationTokenSource();
    try {
      await activate('onCustomEditor:' + viewType);
      const provider = providers.get(viewType);
      if (!provider) {
        if (readError) send({ type: 'noEditor', path });
        throw new Error('No custom editor registered for ' + viewType);
      }
      if (restored && (!provider.binary || provider.owner !== restored.extension || viewType !== restored.viewType)) {
        throw new Error('A different custom editor owns this recovered draft');
      }
      if (!restored && auto && !readError && !docs.has(path)) return;
      if (provider.binary && docs.isDirty(path)) throw new Error('Save changes before switching to a binary editor');
      if (!provider.binary) await docs.open(uri, false, { background: !!target });
      if (current) await panels.dispose(current.id, true);
      const entry = { viewType, id, path };
      if (provider.binary) {
        // A crash after save, revert or undo can leave an index entry
        // referencing a backup the provider already removed. Only drop the
        // exact stale checkpoint the native session still owns.
        if (restored?.local && !localBackup(restored, storage)) {
          const reply = await request({ type: 'missingCustomBackup', draft: restored });
          if (!reply.ok) throw new Error('Cannot clear missing custom editor backup');
          recovery.delete(path);
          restored = undefined;
          send({ type: 'message', level: 'warn', text: 'Backup for ' + basename(path) +
            ' is missing. Opening the version on disk.' });
        }
        const stamp = restored?.stamp ?? fileStamp(path);
        const { editable } = await api.$createCustomDocument(uri, viewType, restored?.backupId, undefined, source.token);
        if (restored && !editable) {
          await api.$disposeCustomDocument(uri, viewType);
          throw new Error('The custom editor no longer allows edits');
        }
        entry.model = customDocument({ api, uri, viewType, id, send, editable, request, restored,
          recovery: containingFolder(folders, path) ? recovery : undefined, owner: provider.owner, storage, stamp });
      }
      editors.set(path, entry);
      const title = basename(path);
      panels.create(id, {
        title, viewType, placement: target, options: {}, custom: { path, binary: provider.binary, restored: !!restored, auto: !!auto, reopen },
        iconOwner: provider.owner.toLowerCase(), find: provider.options?.enableFindWidget === true,
        dirty: entry.model?.dirty,
        willDispose() {
          source.dispose(true);
          navigation.dispose(id);
        },
        dispose() {
          if (editors.get(path) === entry) editors.delete(path);
          return entry.model?.dispose();
        },
      }, provider.owner);
      try {
        await api.$resolveCustomEditor(uri, id, viewType, {
          title, contentOptions: {}, options: provider.options, active: !target?.preserveFocus,
        }, target?.column >= 0 ? target.column : 0, source.token);
        panels.publish(id);
        if (provider.navigation && providers.get(viewType) === provider && editors.get(path) === entry) {
          await navigation.resolve(entry, source.token);
        }
        if (restored && fileStamp(path) !== restored.stamp) {
          send({ type: 'message', level: 'warn', text: 'Restored ' + basename(path) + ' with a changed file on disk. Saving is blocked to protect both versions.' });
        }
      } catch (error) {
        await panels.dispose(id, true);
        throw error;
      }
    } finally {
      opening.delete(path);
      if (editors.get(path)?.id !== id) source.dispose(true);
    }
  }

  async function saveAs(editor, event, editable, revision) {
    const { destination, overwrite } = event;
    if (event.revision !== revision || !isAbsolute(destination)) throw new Error('Stale Save As request');
    const path = URI.file(join(realpathSync(dirname(destination)), basename(destination))).fsPath;
    const before = lstatSync(path, { throwIfNoEntry: false });
    if (before && (!before.isFile() || before.nlink !== 1 || !overwrite)) {
      throw new Error('Save As destination changed or is not a regular, unlinked file');
    }
    const dest = before ? URI.file(realpathSync(path)).fsPath : path;
    if (dest === editor.path || editors.has(dest) || opening.has(dest) || docs.has(dest) || recovery?.has(dest)) {
      throw new Error('The destination is already open or has a recovery copy');
    }
    opening.add(dest);
    try {
      if (editable) {
        await api.$onSaveAs(URI.file(editor.path), editor.viewType, URI.file(dest), CancellationToken.None);
      } else {
        await copyFile(editor.path, dest, overwrite ? 0 : constants.COPYFILE_EXCL);
      }
    } finally {
      opening.delete(dest);
    }
    if (!lstatSync(dest).isFile() || docs.has(dest) || editors.has(dest)) return;
    await open({ path: dest, viewType: editor.viewType });
    // Providers can resolve before their first webview HTML assignment.
    await new Promise(resolve => setImmediate(resolve));
    const targetId = editors.get(dest)?.id;
    if (targetId && (await request({ type: 'customSavedAs', id: editor.id, targetId, path: dest, revision })).ok) {
      return targetId;
    }
  }
  function saveTarget(path) {
    const editor = editors.get(path);
    if (!editor?.model) return;
    const { id, model } = editor;
    const { revision } = model;
    return {
      target: { kind: 'binary', path, id, revision },
      save(action) {
        if (editors.get(path) !== editor || model.revision !== revision) return false;
        return model.run('save', false, action?.action === 'saveAs'
          ? (editable, base) => saveAs(editor, action, editable, base) : undefined);
      },
    };
  }
  function focused() {
    return [...editors.values()].find(editor => panels.focused() === editor.id);
  }
  return {
    open, restore, saveTarget,
    navigation: navigation.navigate, invalidate: navigation.invalidate,
    symbolTarget: navigation.symbolTarget, shutdown: navigation.shutdown,
    dirtyTargets: () => [...editors.values()].filter(e => e.model?.dirty()).map(e => saveTarget(e.path)),
    focused,
    run(event) {
      const editor = [...editors.values()].find(item => item.id === event.id);
      return editor?.model?.run(event.action, event.close, event.action === 'saveAs'
        ? (editable, revision) => saveAs(editor, event, editable, revision) : undefined);
    },
    service: {
      $registerTextEditorProvider(extension, viewType, options, capabilities) {
        providers.set(viewType, { binary: false, options, owner: extension.id.value, navigation: !!capabilities?.supportsNavigation });
      },
      $registerCustomEditorProvider(extension, viewType, options) {
        providers.set(viewType, { binary: true, options, owner: extension.id.value });
      },
      $unregisterEditorProvider(viewType) {
        providers.delete(viewType);
        navigation.unregister(viewType);
      },
      $onDidChangeCustomTextEditorSelection: navigation.selection,
      $onDidEdit: change,
      $onContentChange: (uri, viewType) => change(uri, viewType),
    },
  };
}
