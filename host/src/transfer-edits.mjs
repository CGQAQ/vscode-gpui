import { setTimeout as delay } from 'node:timers/promises';
import { createCopy } from './copy.mjs';
import { clipboardImage, droppedTexts, transferFiles } from './drop-files.mjs';
import { EditPositions } from './text-edits.mjs';
import { randomUUID } from 'node:crypto';
import { encodeBase64 } from 'vs/base/common/buffer.js';
import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { matchesMimeType } from 'vs/base/common/dataTransfer.js';
import { Range } from 'vs/editor/common/core/range.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { DocumentPasteTriggerKind } from 'vs/workbench/api/common/extHostTypes.js';
import { resourceOf } from './texts.mjs';
import { localProgressId } from './ui-native.mjs';
import { say } from './words.mjs';

const contains = (prefix, kind) => typeof kind === 'string' &&
  (prefix === '' || prefix === kind || kind.startsWith(prefix + '.'));

// Keep provider order stable, except when an edit explicitly defers to
// another kind. A cycle should not make either action disappear.
function ordered(items) {
  const seen = new Set(), result = [];
  function visit(item) {
    if (seen.has(item)) return;
    seen.add(item);
    for (const prefix of item.edit.yieldTo ?? []) {
      for (const other of items) if (contains(prefix, other.kind)) visit(other);
    }
    result.push(item);
  }
  items.forEach(visit);
  return result;
}

// What providers can do with a copy or an ordinary paste.
const pasteTypes = list => list.flatMap(meta => meta.supportsPaste ? meta.pasteMimeTypes ?? [] : []);
function ways(list) {
  const types = pasteTypes(list);
  return {
    canCopy: list.some(meta => meta.supportsCopy), canPaste: !!types.length,
    plain: types.some(type => matchesMimeType(type, ['text/plain'])),
  };
}

/** What the settings prefer, or else the first one. */
function preferred(items, kinds) {
  for (const prefix of Array.isArray(kinds) ? kinds : []) {
    const item = typeof prefix === 'string' && items.find(item => contains(prefix, item.kind));
    if (item) return item;
  }
  return items[0];
}

/** The last row of a list with ways to paste or drop. */
const configure = (label, handle) => ({
  handle, label: label === 'Drop' ? say('Configure preferred drop action...') : say('Configure preferred paste action...'), alwaysShow: true,
});
const chooses = label => label === 'Drop' ? 'Select Drop Action' : say('Select Paste Action');

export function createTransferEdits({ places, ext, active, docs, providers, activate, send, request, applyEdits, selections,
  sameSelections, endpoints, versionsOfDocuments }) {
  const api = ext.ExtHostLanguageFeatures;
  const pasteSelectors = new Map(), dropSelectors = new Map(), registrations = new Map();
  const copy = createCopy(api);
  const configured = async label => {
    await request({ type: 'nativeCommand', id: 'workbench.action.configurePreferred' + label + 'Action' });
  };
  let pending, sequence = 0, waits = 0;
  // The last paste or drop, which can still become another one.
  let last;

  function cancel() {
    pending?.source.cancel();
    pending = undefined;
  }

  /**
   * The editor shows at a place that an extension still works, and the user can
   * stop that. Answers with what takes the sign away.
   */
  function waiting({ path, drop, range }, after, edit) {
    const id = ++waits;
    let shown = false;
    const timer = setTimeout(() => {
      shown = true;
      const position = { line: range.endLineNumber - 1, character: range.endColumn - 1 };
      send({ type: 'transferWait', id, place: { path, drop: !!drop, position, edit } });
    }, after);
    return () => {
      clearTimeout(timer);
      if (shown) send({ type: 'transferWait', id });
      shown = false;
    };
  }

  /** The same in the status bar, before the user chooses. */
  function working(label) {
    const state = { type: 'progress', id: localProgressId(), title: label === 'Drop' ? 'Running drop handlers' : say('Running paste handlers'), message: '',
      cancellable: false, place: 'window' };
    let shown = false;
    const timer = setTimeout(() => {
      shown = true;
      send({ ...state, done: false });
    }, 150);
    return () => {
      clearTimeout(timer);
      if (shown) send({ ...state, done: true });
      shown = false;
    };
  }

  function forget() {
    const old = last;
    last = undefined;
    old?.release();
  }

  // Let the native widget handle ordinary paste unless a matching provider
  // can use it. Never send a clipboard payload to probe for support.
  let advertised;
  function advertise() {
    const doc = docs.get(active());
    const matching = doc ? providers(pasteSelectors, doc).map(handle => registrations.get(handle)) : [];
    const all = ways(matching);
    // The editor asks before other extensions than its own see what is pasted.
    const own = matching.filter(meta => meta.builtin);
    const files = pasteTypes(own).some(type => type === 'files' || type === 'text/uri-list' || type.startsWith('image/'));
    const next = all.canCopy || all.canPaste
      ? { path: doc.path, languageId: doc.languageId, ...all, builtin: { ...ways(own), files } } : {};
    const key = JSON.stringify(next);
    if (advertised === key || (!advertised && !next.path)) return;
    advertised = key;
    send({ type: 'pasteSupport', ...next });
  }

  const asRange = s => new Range(s.selectionStartLineNumber, s.selectionStartColumn, s.positionLineNumber, s.positionColumn);

  function prepareCopy(event) {
    const doc = docs.get(active());
    if (!doc || doc.path !== event.path || doc.version !== event.version || !sameSelections(selections(doc), selections(event))) return;
    // A cursor without a selection copies its line, unless the editor says otherwise.
    const positions = new EditPositions(doc.text), ranges = [];
    let last;
    for (const range of selections(doc).map(asRange).sort(Range.compareRangesUsingStarts)) {
      const line = range.startLineNumber;
      if (!range.isEmpty()) ranges.push(range);
      else if (event.lines && line !== last) ranges.push(new Range(line, 1, line, positions.getLineLength(line) + 1));
      last = line;
    }
    const matching = providers(pasteSelectors, doc).map(handle => [handle, registrations.get(handle)])
      .filter(([, meta]) => meta.supportsCopy && (!event.builtin || meta.builtin));
    copy.prepare(event, resourceOf(doc.path), ranges, matching);
  }

  /** `basic` pastes without extensions, because the user didn't want to wait. */
  async function transfer({ readClipboard, textOnly, args, drop, automatic, basic }) {
    cancel();
    forget();
    const doc = docs.get(active());
    if (!doc) return;
    const { path, text, version, languageId } = doc;
    if (drop && (path !== drop.path || version !== drop.version)) return;
    const before = selections(doc);
    if (automatic && (path !== automatic.path || version !== automatic.version ||
      !sameSelections(before, selections(automatic)))) return;
    const position = drop && { lineNumber: drop.position.line + 1, column: drop.position.character + 1 };
    if (drop) new EditPositions(text).offset(position.lineNumber, position.column, 'drop');
    const ranges = drop ? [Range.fromPositions(position)] : before.map(asRange);
    const uri = resourceOf(path);
    const versions = versionsOfDocuments();
    const source = new CancellationTokenSource();
    const token = source.token;
    const current = () => {
      const next = docs.get(path);
      return !token.isCancellationRequested && path === active() && next?.version === version &&
        next.text === text && next.languageId === languageId && sameSelections(before, selections(next));
    };
    const session = pending = { source, current, handles: new Set() };
    const caches = [];
    let ready = () => {};
    const release = () => {
      for (const [handle, cacheId] of caches.splice(0)) {
        const result = drop ? api.$releaseDocumentOnDropEdits(handle, cacheId) : api.$releasePasteEdits(handle, cacheId);
        result.catch(console.warn);
      }
    };
    const selectors = drop ? dropSelectors : pasteSelectors;
    const label = drop ? 'Drop' : 'Paste';
    try {
      // Use the same consent queue as vscode.env.clipboard. An extension can
      // invoke this command too, so it must never bypass the native prompt.
      const clipboard = drop ? undefined : automatic ?? await readClipboard();
      if (!current()) return;
      const paths = drop?.paths ?? clipboard?.paths;
      const files = paths ? await transferFiles(paths, places, drop?.part)
        : drop?.texts ? droppedTexts(drop.texts) : clipboard?.image && clipboardImage(clipboard.image);
      const value = clipboard?.text;
      if (!current() || (!files && !value)) return;
      const only = typeof args?.kind === 'string' ? args.kind : undefined;
      const preferences = textOnly ? ['text.plain'] : only !== undefined ? [only] :
        Array.isArray(args?.preferences) ? args.preferences.filter(v => typeof v === 'string') : undefined;
      const accepts = kind => !preferences || preferences.some(prefix => contains(prefix, kind));
      const data = files?.data ?? { items: [['text/plain', { id: randomUUID(), asString: value }]] };
      const context = { only, triggerKind: automatic ? DocumentPasteTriggerKind.Automatic : DocumentPasteTriggerKind.PasteAs };
      let items = [];
      if (!textOnly && !basic) {
        const { path } = doc, range = ranges[0];
        ready = drop || automatic ? waiting({ path, drop, range }, 500) : working(label);
        session.stop = () => {
          const again = automatic && current();
          cancel();
          return again && transfer({ automatic, basic: true });
        };
        if (!automatic) await Promise.all([activate('onLanguage:' + languageId), activate('onLanguage')]);
        if (!current()) return;
        const matching = providers(selectors, doc);
        if (clipboard?.copyId) {
          await copy.merge(clipboard, data, matching.flatMap(handle => registrations.get(handle).pasteMimeTypes ?? []));
          if (!current()) return;
        }
        const types = files?.types ?? data.items.map(([mime]) => mime);
        const handles = matching.filter(handle => {
          const meta = registrations.get(handle);
          if (!meta || (automatic?.builtin && !meta.builtin)) return false;
          if (drop) return !meta.dropMimeTypes || meta.dropMimeTypes.some(type => matchesMimeType(type, types));
          return meta.supportsPaste && meta.pasteMimeTypes?.some(type => matchesMimeType(type, types)) &&
            (!preferences || meta.providedPasteEditKinds?.some(accepts));
        });
        session.handles = new Set(handles);
        const requestId = ++sequence;
        if (files) Object.assign(session, { requestId, resolve: files.resolve });
        const fetching = Promise.all(handles.map(async handle => {
          try {
            const edits = drop
              ? await api.$provideDocumentOnDropEdits(handle, requestId, uri, position, data, token)
              : await api.$providePasteEdits(handle, requestId, uri, ranges, data, context, token);
            if (!edits?.length) return [];
            const cache = edits[0]._cacheId[0];
            if (automatic && !current()) {
              await api.$releasePasteEdits(handle, cache);
              return [];
            }
            caches.push([handle, cache]);
            return edits.map(edit => ({ handle, edit, kind: drop ? edit.kind : edit.kind?.value })).filter(item => accepts(item.kind));
          } catch (error) {
            if (current()) send({ type: 'message', level: 'warn', text: label + ' provider failed. ' + error.message });
            return [];
          }
        }));
        const groups = await raceCancellation(fetching, token);
        ready();
        if (!current() || !groups) return;
        items = groups.flat().slice(0, 500);
      }
      if (files) items.push(...files.defaults.filter(item => accepts(item.kind)));
      else if (accepts('text.plain')) items.push({ kind: 'text.plain', edit: { title: say('Insert Plain Text'), insertText: value } });
      if (!items.length && basic) return;
      if (!items.length && preferences) {
        const kinds = preferences.join(', ') || say('empty');
        const text = drop ? `No drop edits for '${kinds}' found` : say`No paste edits for '${kinds}' found`;
        return send({ type: 'message', level: 'info', text });
      }
      if (!items.length) return send({ type: 'message', level: 'info', text: 'No matching paste action is available.' });
      items = ordered(items);
      let choice;
      const quick = drop ?? automatic;
      if (quick) choice = preferred(items, quick.preferences);
      else if (preferences) {
        for (const prefix of preferences) {
          choice = items.find(item => contains(prefix, item.kind));
          if (choice) break;
        }
      } else {
        const rows = items.map(({ edit, kind }, handle) => ({ handle, label: edit.title, description: kind }));
        const result = await request({ type: 'pick', title: label + ' As', placeholder: chooses(label),
          items: [...rows, configure(label, items.length)] }, token);
        if (!result.ok || !Number.isInteger(result.value)) return;
        if (result.value === items.length) return configured(label);
        choice = items[result.value];
      }
      if (!current() || !choice) return;
      const what = { path, text, ranges, uri, files, label, items, choice, drop, automatic, release,
        handles: session.handles, requestId: session.requestId, resolve: session.resolve };
      const choices = !!quick?.chooses && items.length > 1;
      const result = await insert(what, { version, versions, before, current, token, choices, session });
      if (result === 'failed') {
        cancel();
        return transfer({ automatic, basic: true });
      }
      if (result && choices) last = what;
    } finally {
      ready();
      if (pending === session) pending = undefined;
      source.dispose();
      if (last?.release !== release) release();
    }
  }

  /** Whether the text has changed, or 'failed' if a paste can do without the extension. */
  async function insert({ path, ranges, uri, files, label, choice, drop, automatic }, { version, versions, before, current, token, choices, session }) {
    // The editor knows more about its own text, such as columns.
    if (automatic && !files && choice.handle === undefined) {
      send({ type: 'defaultPaste', path, version, choices });
      return true;
    }
    const { handle, edit } = choice;
    let resolved;
    if (registrations.get(handle)?.supportsResolve) {
      const resolving = drop ? api.$resolveDropEdit(handle, edit._cacheId, token)
        : api.$resolvePasteEdit(handle, edit._cacheId, token);
      session.stop = cancel;
      const ready = waiting({ path, drop, range: ranges[0] }, 150, edit.title);
      try {
        resolved = await raceCancellation(resolving, token);
      } catch (error) {
        if (!current()) return false;
        send({ type: 'message', level: 'error', text: say`Error resolving edit '${edit.title}':\n${error.message}` });
        return automatic ? 'failed' : false;
      } finally {
        ready();
      }
    }
    if (!current()) return false;
    const insertion = resolved?.insertText ?? edit.insertText;
    const literal = typeof insertion === 'string';
    // Code OSS sends {snippet} on provision and SnippetString on resolve.
    const template = literal ? insertion : insertion?.snippet ?? insertion?.value;
    if (typeof template !== 'string') throw new Error('Invalid ' + label + ' edit');
    const edits = [...((resolved?.additionalEdit ?? edit.additionalEdit)?.edits ?? [])];
    if (template) {
      const body = literal ? SnippetParser.escape(template) + '$0' : template;
      edits.unshift(...ranges.map(range => ({
        resource: uri, versionId: version,
        textEdit: { range, text: body, insertAsSnippet: true, keepWhitespace: literal },
      })));
    }
    // New files get the bytes of the ones that were dropped or pasted.
    for (const [index, { options }] of edits.entries()) {
      if (options?.contents?.type !== 'dataTransferItem') continue;
      if (!files) throw new Error('The clipboard has no files.');
      const value = encodeBase64(await files.resolve(options.contents.id));
      if (!current()) return false;
      edits[index] = { ...edits[index], options: { ...options, contents: { type: 'base64', value } } };
    }
    const guard = { path, before: endpoints(before[0]), current, token };
    if (await applyEdits(edits, versions, guard)) {
      if (choices) send({ type: 'transferChoices', path, drop: !!drop });
      return true;
    }
    if (current()) send({ type: 'message', level: 'warn', text: 'The ' + label.toLowerCase() + ' edit could not be applied.' });
    return false;
  }

  /** Lets the user choose another way, then undoes the last one. */
  async function change({ path, version }) {
    const what = last;
    const doc = docs.get(path);
    if (what?.path !== path || path !== active() || doc?.version !== version) return;
    cancel();
    const source = new CancellationTokenSource(), { token } = source;
    let expected = version;
    const current = () => {
      const next = docs.get(path);
      return !token.isCancellationRequested && path === active() && last === what && (expected === undefined || next?.version === expected);
    };
    const session = pending = { source, current, handles: what.handles, requestId: what.requestId, resolve: what.resolve };
    try {
      const { items, choice, label, text } = what;
      const rows = items.map(({ edit }, handle) => ({
        handle, label: edit.title, description: items[handle] === choice ? 'current' : undefined,
      }));
      const { ok, value } = await request({ type: 'pick', placeholder: chooses(label),
        items: [...rows, configure(label, items.length)] }, token);
      if (!ok || !current()) return;
      if (value === items.length) return configured(label);
      if (!items[value] || items[value] === choice) return;
      expected = undefined;
      await request({ type: 'nativeCommand', id: 'undo' });
      // The change can arrive after the answer.
      for (let tries = 0; docs.get(path)?.text !== text && tries < 40; tries++) await delay(50);
      const next = docs.get(path);
      if (next?.text !== text || !current()) return;
      expected = next.version;
      what.choice = items[value];
      await insert(what, { version: expected, versions: versionsOfDocuments(), before: selections(next), current, token, choices: true, session });
    } finally {
      if (pending === session) pending = undefined;
      source.dispose();
    }
  }

  async function resolveFile(handle, requestId, id) {
    const session = pending;
    if (session?.requestId !== requestId || !session?.resolve || !session.handles.has(handle) ||
        !session.current()) throw new Error('Expired file transfer');
    const bytes = await session.resolve(id);
    if (pending !== session || !session.current()) throw new Error('Expired file transfer');
    return bytes;
  }

  return {
    cancel,
    paste: (readClipboard, textOnly, args) => transfer({ readClipboard, textOnly, args }),
    drop: drop => transfer({ drop }),
    changeTransfer: change,
    /** The user doesn't want to wait for the extension. */
    stopTransfer: async () => pending?.stop?.(),
    prepareCopy, clearCopy: copy.clear,
    automaticPaste: automatic => transfer({ automatic }),
    services: {
      $registerPasteEditProvider(handle, selector, metadata) {
        pasteSelectors.set(handle, selector);
        registrations.set(handle, { ...metadata, builtin: selector.every(filter => filter.isBuiltin) });
        advertise();
      },
      $registerDocumentOnDropEditProvider(handle, selector, metadata) {
        dropSelectors.set(handle, selector);
        registrations.set(handle, metadata ?? {});
      },
      $resolveDocumentOnDropFileData: resolveFile,
      $resolvePasteFileData: resolveFile,
    },
    invalidate() {
      if (pending && !pending.current()) cancel();
      if (pasteSelectors.size) advertise();
    },
    unregister(handle) {
      if (pending?.handles.has(handle)) cancel();
      if (last?.handles.has(handle)) forget();
      copy.unregister(handle);
      if (pasteSelectors.delete(handle)) advertise();
      dropSelectors.delete(handle);
      registrations.delete(handle);
    },
  };
}
