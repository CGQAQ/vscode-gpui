import { randomUUID } from 'node:crypto';
import { constants, lstatSync, realpathSync, statSync } from 'node:fs';
import { copyFile, writeFile } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, posix, sep } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { match } from 'vs/base/common/glob.js';
import { extUri } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { ByteSize, FileType } from 'vs/platform/files/common/files.js';
import { placement } from './panels.mjs';
import { isAddress, isThere } from './remote/authorities.mjs';
import { isUntitled, keyOf, resourceOf } from './texts.mjs';
import { say } from './words.mjs';
import { containingFolder } from './workspace.mjs';
import { localBackup, registerBackupWriter, retireRestored } from './custom-backups.mjs';
import { createCustomNavigation } from './custom-navigation.mjs';
import { compares, createCustomComparisons } from './custom-comparisons.mjs';

function fileStamp(path) {
  const info = statSync(path, { bigint: true });
  return [info.dev, info.ino, info.size, info.mtimeNs].join(':');
}

/** The name of a file for people, by its key. */
const nameOf = path => posix.basename(resourceOf(path).path);
const isHere = uri => uri.scheme === 'file';

const textEditor = { viewType: 'default', displayName: say('Text Editor') };
// The text editor comes after the editors that open by default.
const rank = ({ priority }) => {
  const kind = typeof priority === 'string' ? priority : priority?.textEditor;
  return kind === 'option' ? 1 : kind === 'explicit' ? 0 : 3;
};

/** The same for comparisons. A priority without `diffEditor` says nothing about them. */
export const comparedRank = ({ priority, from }) => {
  switch (priority?.diffEditor) {
    case 'default': return 3;
    // Only the built-in extensions can say this.
    case 'builtin': return from ? 3 : 2;
    case 'option': return 1;
    default: return 0;
  }
};

// Native code draws these. An extension's editor for the same files wins.
const imageEditor = 'imagePreview.previewEditor';
const nativeEditors = [
  { viewType: imageEditor, displayName: say('Image Preview'),
    selector: [{ filenamePattern: '*.{jpg,jpe,jpeg,png,bmp,gif,ico,webp,avif,svg}' }] },
  { viewType: 'vscode.audioPreview', displayName: say('Audio Preview'), selector: [{ filenamePattern: '*.{mp3,wav,ogg,oga}' }] },
  { viewType: 'vscode.videoPreview', displayName: say('Video Preview'), selector: [{ filenamePattern: '*.{mp4,webm}' }] },
  { viewType: 'vscode.pdfPreview', displayName: 'PDF Preview', selector: [{ filenamePattern: '*.pdf' }] },
];
export function matches(path, editor, scheme = 'file') {
  const whole = scheme === 'file' ? path : scheme + ':' + path;
  return editor.selector?.some(({ filenamePattern: pattern }) =>
    typeof pattern === 'string' && match(pattern, pattern.includes('/') ? whole : basename(path), { ignoreCase: true }));
}

const isDefault = ({ priority }) => !['option', 'explicit'].includes(typeof priority === 'string' ? priority : priority?.textEditor);

// The settings can name the editor for some files. The longest pattern counts.
function associated(settings, key, path, scheme) {
  const [rule] = Object.entries(settings.getValue(key) ?? {})
    .filter(([filenamePattern, id]) => typeof id === 'string' && matches(path, { selector: [{ filenamePattern }] }, scheme))
    .sort(([a], [b]) => b.length - a.length);
  return rule?.[1];
}

// Pictures, sounds and videos can be compared, but no PDF files.
const comparable = nativeEditors.filter(({ viewType }) => viewType !== 'vscode.pdfPreview');

/** Whether an editor of a comparison is one that needs no extension. */
export const isShown = id => id === 'default' || comparable.some(({ viewType }) => viewType === id);

// Whether a comparison shows pictures, sounds or videos. Must agree with the
// window, which decides the same for its own comparisons.
export function comparesImages(settings, path) {
  for (const key of ['workbench.diffEditorAssociations', 'workbench.editorAssociations']) {
    const id = associated(settings, key, path);
    if (id === 'default') return false;
    if (comparable.some(({ viewType }) => viewType === id)) return true;
  }
  return comparable.some(editor => matches(path, editor));
}

// CustomDocument providers own their bytes. Code - OSS retains the undo/redo
// closures and assigns opaque edit IDs. Discard unreachable IDs after branching.
// Every page of the document hears what happens to it.
function customDocument({ api, uri, viewType, pages, send, editable, fixed, recovery, request, restored, unsaved, owner, storage, stamp, stampOf }) {
  const path = keyOf(uri);
  let timer, writing, retireBackup, disposed = false;
  function cancel() {
    clearTimeout(timer);
    if (!writing?.commit) writing?.source.cancel();
  }
  function schedule() {
    cancel();
    if (!recovery?.ready || !editable || disposed || !dirty() || busy) return;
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
    async function checkpoint(backupId, local, retire) {
      if (source.token.isCancellationRequested || disposed || version !== revision) return false;
      const draft = { path, viewType, extension: owner, backupId, stamp: stamp ?? '', local };
      if (local && !localBackup(draft, storage)) return false;
      state.commit = request({ type: 'customBackup', id: [...pages][0], revision: version, draft });
      const { ok, value } = await state.commit;
      if (!ok && value !== 'rejected') throw new Error('Checkpoint interrupted');
      if (ok) {
        retireBackup = retire;
        recovery.drafts.set(path, draft);
        if (restored && restored.backupId !== backupId) retireRestored(restored, storage, send);
        restored = undefined;
      }
      return ok;
    }
    const unregister = registerBackupWriter(uri, viewType, checkpoint);
    try {
      // The extension host of a server asks nobody first. It only says what
      // the copy is called.
      state.done = api.$backup(uri, viewType, source.token).then(id => state.commit || typeof id !== 'string' || !id ? undefined : checkpoint(id, false));
      await state.done;
    } catch {
      if (!source.token.isCancellationRequested && !disposed) {
        send({ type: 'message', level: 'warn', text: 'Cannot back up ' + nameOf(path) + '. Save your changes before closing.' });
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
  let cursor = 0, saved = restored || unsaved ? -1 : 0, revision = 0, busy = false;
  // Nobody can save an old version, whatever its page allows.
  const dirty = () => !fixed && cursor !== saved;
  function publish(by, close = false, savedAs) {
    if (!dirty()) {
      // Code - OSS handles backup deletion on save, revert and undo. Save
      // As leaves the old document intact until the new panel is attached.
      if (savedAs) retireBackup?.();
      retireBackup = undefined;
      recovery?.drafts.delete(path);
      retireRestored(restored, storage, send);
      restored = undefined;
    }
    const others = [...pages].filter(id => id !== by);
    for (const id of others) send({ type: 'customState', id, revision, dirty: dirty(), close: false });
    // This page can close, so it is the last one.
    if (by) send({ type: 'customState', id: by, revision, dirty: dirty(), close: close && !dirty(), savedAs });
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
  async function run(action, { by = [...pages][0], close, saveCopy } = {}) {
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
        const target = await saveCopy(editable, base);
        if (!disposed && revision === base && target) {
          saved = cursor;
          publish(by, true, target.id);
          return true;
        }
        send({ type: 'message', level: 'warn', text: 'Saved a copy. The original editor was not replaced.' });
        return false;
      } else if (action === 'save') {
        if (stamp && await stampOf(uri) !== stamp) throw new Error('File changed on disk. The custom editor draft was kept.');
        await api.$onSave(uri, viewType, CancellationToken.None);
        if (stamp) stamp = await stampOf(uri);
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
      publish(by, close);
      return action !== 'save' || !dirty();
    } finally {
      busy = false;
      schedule();
    }
  }
  return { change, run, dirty, schedule, get revision() { return revision; }, dispose() {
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
      id: editor.viewType, label: editor.displayName, from: editor.from, optional: rank(editor) < 3, compares: comparedRank(editor), help: editor.help,
      include: patterns((editor.selector ?? []).map(({ filenamePattern }) => filenamePattern)),
    })),
    ...notebooks.map(({ type, displayName, priority, selector = [] }) => ({
      id: type, label: displayName || type, notebook: true, optional: ![undefined, 'default'].includes(priority),
      include: patterns(selector.map(s => typeof s === 'string' ? s : s.filenamePattern ?? s.include ?? s.pattern)),
      exclude: patterns(selector.map(s => s.excludeFileNamePattern ?? s.exclude)),
    })),
  ].filter(editor => editor.include.length);
}

export function createCustomEditors({ ext, activate, request, send, docs, panels, contributions, folders, storage, notebooks, settings, files, enabled, configuration, tabs }) {
  const api = ext.ExtHostCustomEditors;
  const navigation = createCustomNavigation({ api, docs, panels, send });
  const providers = new Map();
  // A document of an extension or a text, and the ids of the pages that show it.
  const editors = new Map();
  const opening = new Set();
  const editorOf = (path, viewType) => editors.get(JSON.stringify([path, viewType]));
  const editorsOf = path => [...editors.values()].filter(editor => editor.path === path);
  const pageOwner = id => [...editors.values()].find(editor => editor.pages.has(id));
  /** The pages that are tabs. The others are in a comparison. */
  const tabsOf = editor => [...editor?.pages ?? []].filter(id => !editor.compared.has(id));
  // A text can have any number of pages. An extension says it for its documents.
  const several = viewType => !providers.get(viewType)?.single;

  /** The editors whose condition is met. The others are as good as unknown. */
  const offered = () => contributions.filter(({ when }) => !when || enabled(when));

  /** Whether a file has more bytes than an editor wants to open by itself. */
  async function isLarger(uri, limit) {
    const text = docs.editorDocument(keyOf(uri))?.text;
    if (text !== undefined) return text.length > limit || Buffer.byteLength(text) > limit;
    try {
      return (isHere(uri) ? statSync(uri.fsPath) : await files().$stat(uri)).size > limit;
    } catch { return false; }
  }

  /** Tells whether somebody has changed a file. Nobody knows how the times of an extension's files work, so those have none. */
  async function stampOf(uri) {
    if (isHere(uri)) return fileStamp(uri.fsPath);
    if (uri.scheme !== 'vscode-remote' || !isThere(uri)) return;
    const { mtime, size } = await files().$stat(uri);
    return mtime + ':' + size;
  }

  const inFolders = uri => isHere(uri) ? !!containingFolder(folders.filter(folder => isHere(folder.uri)), uri.fsPath)
    : isThere(uri) && folders.some(folder => extUri.isEqualOrParent(uri, folder.uri));

  // The window knows its groups: the page of this file in the group where
  // another one would open.
  async function pageThere(path, target) {
    const ids = editorsOf(path).flatMap(tabsOf);
    if (!ids.length) return;
    const { ok, value } = await request({ type: 'customPlace', ids, ...target });
    return ok && typeof value === 'string' ? value : undefined;
  }
  // The window can keep copies as soon as it has told which there are.
  const recovery = { ready: false, drafts: new Map() };
  async function restore({ drafts }) {
    if (recovery.ready) return;
    recovery.ready = true;
    for (const draft of drafts) recovery.drafts.set(draft.path, draft);
    for (const editor of editors.values()) editor.model?.schedule();
    for (const draft of drafts) {
      try {
        if (!inFolders(resourceOf(draft.path)) || !isAddress(draft.path) && URI.file(realpathSync(draft.path)).fsPath !== draft.path) {
          throw new Error('Invalid recovery file');
        }
        await open({ path: draft.path, viewType: draft.viewType, replaces: draft.replaces ?? undefined });
      } catch {
        send({ type: 'message', level: 'warn', text: 'Could not restore ' + nameOf(draft.path) +
          ' with ' + draft.extension + '. The saved draft was kept.' });
      }
    }
  }
  /** A file or a folder has another name now. What is not saved goes along. */
  function moved({ path, newPath }) {
    const { drafts } = recovery;
    for (const [old, draft] of [...drafts]) {
      if (old !== path && !old.startsWith(path + (isAddress(path) ? '/' : sep))) continue;
      const to = newPath + old.slice(path.length);
      drafts.delete(old);
      drafts.set(to, { ...draft, path: to });
    }
  }
  function change(resource, viewType, edit) {
    editorOf(keyOf(URI.revive(resource)), viewType)?.model?.change(edit);
  }

  /** The editor that opens by itself for what is no file. */
  function usual({ scheme, path }) {
    const own = associated(settings(), 'workbench.editorAssociations', path, scheme);
    if (own === 'default' || contributions.some(item => item.viewType === own)) {
      return offered().some(item => item.viewType === own) ? own : 'default';
    }
    return offered().find(item => isDefault(item) && matches(path, item, scheme))?.viewType;
  }

  /** The editors for a file: those of extensions, of the app, and notebooks. A new text can have `any` of the first. */
  function editorsFor(path, uri, any) {
    const local = isHere(uri);
    const fits = item => any || (local ? matches(path, item) : matches(uri.path, item, uri.scheme));
    return {
      own: offered().filter(fits), native: nativeEditors.filter(item => (local || isThere(uri)) && matches(uri.path, item)),
      books: local ? notebooks.typesOf(path) : isThere(uri) ? notebooks.typesOf(uri.path) : [],
    };
  }

  /** The user closes the list without a choice, or gets no list if only the text editor is left. */
  async function choose(title, { own, native, books }, readError) {
    const choices = [...own, ...books, ...native, textEditor];
    if (readError && choices.length === 1) return 'default';
    const response = await request({
      type: 'pick', placeholder: 'Select editor for ' + title,
      items: choices.map(({ displayName, viewType }, handle) => ({
        label: displayName || viewType, description: viewType, handle,
      })),
    });
    return response.ok ? choices[response.value]?.viewType : undefined;
  }

  /** Ask about each file, and open them only if all have an answer. */
  async function reopen(files) {
    const chosen = [];
    for (const { path, readError, options } of files) {
      const uri = resourceOf(path);
      const viewType = await choose(posix.basename(uri.path), editorsFor(path, uri, isUntitled(path)), readError);
      if (!viewType) return;
      // The first one opens last, so that it shows.
      chosen.unshift({ path, viewType, readError, options });
    }
    let failed;
    for (const file of chosen) await open(file).catch(error => { failed = error; });
    if (failed) throw failed;
  }

  /**
   * The window hears why the tab `replaces` gets no page. With `quiet` nobody else does.
   */
  async function open(event) {
    try {
      const result = await openEditor(event);
      if (!result?.opened) return result;
      // Whoever asked for the page can look for its tab now.
      if (!event.auto && !event.quiet) await tabs.appears('custom:' + result.opened, result.token);
    } catch (error) {
      const { path, replaces, quiet } = event;
      if (replaces) send({ type: 'noEditor', path, replaces, error: error.message });
      if (!quiet) throw error;
    }
  }
  async function openEditor({ path, viewType, pick, auto, wanted, toggle, shown, readError, options, reopen, replaces, quiet }) {
    let uri = resourceOf(path);
    const local = isHere(uri), isFile = local || isThere(uri);
    if (local) {
      path = URI.file(realpathSync(path)).fsPath;
      if (!statSync(path).isFile()) throw new Error('Expected a file');
      uri = URI.file(path);
    }
    const title = local ? basename(path) : posix.basename(uri.path) || uri.authority;
    const asNotebook = viewType => send({ type: 'reopenAs', path, notebook: true, viewType });
    let restored = recovery.drafts.get(path);
    if (restored && !viewType && !pick) viewType = restored.viewType;
    const { own: matchesPath, native, books } = editorsFor(path, uri);
    const defaults = matchesPath.filter(isDefault);
    const byItself = !viewType && !pick && !toggle;
    // The window tells what the settings say when it asks.
    if (byItself && !auto) wanted ??= associated(settings(), 'workbench.editorAssociations', uri.path, uri.scheme);
    const known = wanted === 'default' || [...contributions, ...books].some(item => item.viewType === wanted);
    // The settings can name an editor whose condition is not met.
    if (contributions.some(item => item.viewType === wanted) && !offered().some(item => item.viewType === wanted)) wanted = 'default';
    if (byItself && known) viewType = wanted;
    if (auto && viewType === 'default') viewType = undefined;
    else if (!viewType && !pick && defaults.length === 1) viewType = defaults[0].viewType;
    if (byItself && !(auto && wanted === 'default')) {
      const book = books.find(item => viewType ? item.viewType === viewType : !defaults.length && !item.optional);
      if (book) return auto ? asNotebook(book.viewType) : notebooks.open(path, options, book.viewType);
    }
    const own = byItself && contributions.find(item => item.viewType === viewType);
    if (typeof own?.maxFileSize === 'number' && await isLarger(uri, own.maxFileSize)) {
      send({ type: 'message', level: 'info', silent: true, text: say`Opened this file in the Text Editor because it is larger than ${ByteSize.formatSize(own.maxFileSize)}, the limit for the ${own.displayName}. Use Reopen Editor With to open it in the ${own.displayName} anyway.` });
      viewType = auto ? undefined : 'default';
      wanted = 'default';
    }
    if (toggle) {
      const front = focused();
      shown ??= (front?.path === path ? front : editorsOf(path)[0])?.viewType ?? (notebooks.typeOf(path) ?? (readError ? undefined : 'default'));
      const all = [...[...matchesPath, ...books, ...native].map(item => [rank(item), item.viewType]), [2, 'default']];
      viewType = all.sort(([a], [b]) => b - a).find(([, id]) => id !== shown)?.[1];
      if (!viewType) return;
    }
    if (pick || (!viewType && defaults.length > 1 && wanted !== 'default')) {
      // The name of a new text says nothing about what it will be.
      const own = pick && isUntitled(path) ? offered() : matchesPath;
      viewType = await choose(title, { own, native, books }, pick && readError);
      if (!viewType) return;
    }
    // The workbench has only one editor for a notebook and its text.
    if (books.some(book => book.viewType === viewType)) return asNotebook(viewType);
    if (viewType === 'default' && notebooks.typeOf(path)) return send({ type: 'reopenAs', path, notebook: false });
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
    // Opening it again in the same group shows the page there. Another group
    // gets a page of its own, unless the extension can only show one.
    const same = viewType ? editorOf(path, viewType) : editorsOf(path).find(editor => tabsOf(editor).length);
    const [page] = tabsOf(same);
    if (page && (!viewType || !several(viewType))) {
      if (quiet) throw new Error('This editor shows a file only once');
      return panels.reveal(page, showOptions);
    }
    const there = replaces ? undefined : await pageThere(path, target);
    if (there && same?.pages.has(there)) return panels.reveal(there, showOptions);
    const current = there && pageOwner(there);
    if (current?.model?.dirty() && current.pages.size === 1) throw new Error('Save or discard changes before switching editors');
    if (nativeEditors.some(item => item.viewType === viewType)) return send({ type: 'noEditor', path, view: viewType });
    if (!viewType || viewType === 'default') {
      const shown = { ...opts, position, background: opts?.inactive };
      if (!isFile) return docs.show(uri, options);
      if (opts?.selection && !opts.inactive) return await docs.showTextDocument(uri, shown) ?? path;
      return docs.open(uri, true, { ...shown, any: !viewType });
    }
    const attempt = JSON.stringify([path, viewType, target?.column, replaces]);
    if (opening.has(attempt)) return;
    opening.add(attempt);
    const id = randomUUID();
    let entry;
    const source = new CancellationTokenSource();
    try {
      await activate('onCustomEditor:' + viewType);
      const provider = providers.get(viewType);
      if (!provider) {
        if (readError) send({ type: 'noEditor', path });
        throw new Error('No custom editor registered for ' + viewType);
      }
      // The window keeps the text, also a new one without a name.
      if (!local && !provider.binary && !docs.owns(uri)) throw new Error('This editor can only show files');
      if (restored && (!provider.binary || provider.owner !== restored.extension || viewType !== restored.viewType)) {
        throw new Error('A different custom editor owns this recovered draft');
      }
      if (!restored && auto && !readError && !docs.has(path)) return;
      if (provider.binary && docs.isDirty(path)) throw new Error('Save changes before switching to a binary editor');
      if (!provider.binary) await docs.open(uri, false, { background: !!target });
      if (current) await panels.dispose(there, true, true);
      entry = enter({ path, uri, viewType }, id);
      const fresh = !entry.ready;
      const ready = entry.ready ??= provider.binary ? start(entry, provider, source.token, { restored }) : Promise.resolve();
      if (fresh) restored = await ready;
      else await ready;
      panels.create(id, {
        title, viewType, placement: target, options: {},
        custom: { path, binary: provider.binary, restored: fresh && !!restored, dirty: !!entry.model?.dirty(), single: !!provider.single, auto: !!auto, reopen, replaces },
        find: provider.options?.enableFindWidget === true,
        dirty: () => entry.pages.size === 1 && entry.model?.dirty(),
        willDispose() {
          source.dispose(true);
          navigation.dispose(id);
        },
        dispose: () => leave(entry, id),
      }, provider.owner);
      try {
        await api.$resolveCustomEditor(uri, id, viewType, {
          title, contentOptions: {}, options: provider.options, active: !target?.preserveFocus,
        }, target?.column >= 0 ? target.column : 0, source.token);
        panels.publish(id);
        if (provider.navigation && providers.get(viewType) === provider && entry.pages.has(id)) {
          await navigation.resolve({ id, path, viewType }, source.token);
        }
        if (fresh && restored?.stamp && await stampOf(uri) !== restored.stamp) {
          send({ type: 'message', level: 'warn', text: 'Restored ' + nameOf(path) + ' with a changed file on disk. Saving is blocked to protect both versions.' });
        }
        return { opened: id, token: source.token };
      } catch (error) {
        await panels.dispose(id, true);
        throw error;
      }
    } catch (error) {
      await leave(entry, id);
      throw error;
    } finally {
      opening.delete(attempt);
      if (!entry?.pages.has(id)) source.dispose(true);
    }
  }

  function enter(place, id) {
    const key = JSON.stringify([place.path, place.viewType]);
    const entry = editors.get(key) ?? { ...place, pages: new Set(), compared: new Set() };
    editors.set(key, entry);
    entry.pages.add(id);
    return entry;
  }

  // The extension opens its document. Returns the draft that it begins with.
  async function start(entry, provider, token, { restored, fixed }) {
    const { path, uri, viewType } = entry;
    // A crash after save, revert or undo can leave an index entry
    // referencing a backup the provider already removed. Only drop the
    // exact stale checkpoint the native session still owns.
    if (restored?.local && !localBackup(restored, storage)) {
      const reply = await request({ type: 'missingCustomBackup', draft: restored });
      if (!reply.ok) throw new Error('Cannot clear missing custom editor backup');
      recovery.drafts.delete(path);
      restored = undefined;
      send({ type: 'message', level: 'warn', text: 'Backup for ' + nameOf(path) +
        ' is missing. Opening the version on disk.' });
    }
    const stamp = restored?.stamp || await stampOf(uri);
    // What a new text file already has goes to the extension.
    const draft = isUntitled(path) && docs.editorDocument(path)?.text;
    const { editable } = await api.$createCustomDocument(uri, viewType, restored?.backupId, draft ? VSBuffer.fromString(draft) : undefined, token);
    if (restored && !editable) {
      await api.$disposeCustomDocument(uri, viewType);
      throw new Error('The custom editor no longer allows edits');
    }
    entry.model = customDocument({ api, uri, viewType, pages: entry.pages, send, editable: editable && !fixed, fixed, request, restored, unsaved: !!draft,
      recovery: inFolders(uri) ? recovery : undefined, owner: provider.owner, storage, stamp, stampOf });
    return restored;
  }

  // The document goes with its last page.
  function leave(entry, id) {
    entry?.compared.delete(id);
    if (!entry?.pages.delete(id) || entry.pages.size) return;
    const key = JSON.stringify([entry.path, entry.viewType]);
    if (editors.get(key) === entry) editors.delete(key);
    return entry.model?.dispose();
  }

  // The file that Save As writes, if it can be written.
  function placeHere(destination, overwrite) {
    const path = URI.file(join(realpathSync(dirname(destination)), basename(destination))).fsPath;
    const before = lstatSync(path, { throwIfNoEntry: false });
    if (before && (!before.isFile() || before.nlink !== 1 || !overwrite)) {
      throw new Error('Save As destination changed or is not a regular, unlinked file');
    }
    return before ? URI.file(realpathSync(path)).fsPath : path;
  }

  const typeThere = async uri => (await files().$stat(uri).catch(() => undefined))?.type;

  /** Write a file without the extension. */
  async function copyTo(editor, target, overwrite) {
    const from = editor.uri;
    if (isThere(from) && isThere(target)) return files().$copy(from, target, { overwrite: !!overwrite });
    if (isHere(from) && isHere(target)) return copyFile(editor.path, target.fsPath, overwrite ? 0 : constants.COPYFILE_EXCL);
    const bytes = await files().$readFile(from);
    if (isHere(target)) await writeFile(target.fsPath, bytes.buffer, { flag: overwrite ? 'w' : 'wx' });
    else await files().$writeFile(target, bytes);
  }

  async function saveAs(editor, id, event, editable, revision) {
    const { destination, overwrite, close } = event, far = isAddress(destination);
    if (event.revision !== revision || !far && !isAbsolute(destination)) throw new Error('Stale Save As request');
    const dest = far ? keyOf(resourceOf(destination)) : placeHere(destination, overwrite), target = resourceOf(dest);
    if (dest === editor.path || editorsOf(dest).length || opening.has(dest) || docs.has(dest) || recovery.drafts.has(dest)) {
      throw new Error('The destination is already open or has a recovery copy');
    }
    opening.add(dest);
    try {
      const before = far ? await typeThere(target) : undefined;
      if (before && (before !== FileType.File || !overwrite)) throw new Error('Save As destination changed or is not a regular file');
      if (editable) await api.$onSaveAs(editor.uri, editor.viewType, target, CancellationToken.None);
      else await copyTo(editor, target, overwrite);
    } finally {
      opening.delete(dest);
    }
    const isWritten = far ? await typeThere(target) === FileType.File : lstatSync(dest).isFile();
    if (!isWritten || docs.has(dest) || editorsOf(dest).length) return;
    // Whoever closes the editor doesn't want another one in its place.
    if (close) return {};
    await open({ path: dest, viewType: editor.viewType });
    // Providers can resolve before their first webview HTML assignment.
    await new Promise(resolve => setImmediate(resolve));
    const [targetId] = editorOf(dest, editor.viewType)?.pages ?? [];
    if (targetId && (await request({ type: 'customSavedAs', id, targetId, path: dest, revision })).ok) {
      return { id: targetId };
    }
  }
  function saveTarget(path) {
    const front = focused();
    const editor = front?.path === path && front.model ? front : editorsOf(path).find(({ model }) => model);
    if (!editor) return;
    const { model, pages } = editor;
    const { revision } = model;
    const id = pages.has(panels.focused()) ? panels.focused() : [...pages][0];
    return {
      target: { kind: 'binary', path, id, revision },
      save(action) {
        if (!pages.has(id) || model.revision !== revision) return false;
        return model.run('save', { by: id, saveCopy: action?.action === 'saveAs'
          ? (editable, base) => saveAs(editor, id, action, editable, base) : undefined });
      },
    };
  }
  const focused = () => pageOwner(panels.focused());
  return {
    offered,
    comparisons: createCustomComparisons({ api, activate, configuration, docs, panels, providers, send, enter, start, leave }),
    open, reopen, restore, moved, saveTarget, usual,
    navigation: navigation.navigate, invalidate: navigation.invalidate,
    symbolTarget: navigation.symbolTarget, shutdown: navigation.shutdown,
    untitledTargets: () => [...editors.values()].filter(e => e.model?.dirty() && isUntitled(e.path)).map(e => saveTarget(e.path)),
    dirtyTargets: () => [...editors.values()].filter(e => e.model?.dirty() && !isUntitled(e.path)).map(e => saveTarget(e.path)),
    focused,
    run(event) {
      const editor = pageOwner(event.id);
      // The page of a text that nobody can write, like the old side of a change.
      if (editor && !editor.model) return event.action === 'saveAs' && saveAs(editor, event.id, event, false, event.revision);
      return editor?.model?.run(event.action, { by: event.id, close: event.close, saveCopy: event.action === 'saveAs'
        ? (editable, revision) => saveAs(editor, event.id, event, editable, revision) : undefined });
    },
    service: {
      $registerTextEditorProvider(extension, viewType, options, capabilities) {
        providers.set(viewType, { binary: false, options, owner: extension.id.value, navigation: !!capabilities?.supportsNavigation, compares: compares(capabilities) });
      },
      $registerCustomEditorProvider(extension, viewType, options, capabilities, supportsMultipleEditorsPerDocument) {
        providers.set(viewType, { binary: true, single: !supportsMultipleEditorsPerDocument, options, owner: extension.id.value, compares: compares(capabilities) });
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
