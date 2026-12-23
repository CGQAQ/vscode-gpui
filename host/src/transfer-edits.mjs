import { createCopy } from './copy.mjs';
import { clipboardImage, transferFiles } from './drop-files.mjs';
import { EditPositions } from './text-edits.mjs';
import { randomUUID } from 'node:crypto';
import { encodeBase64 } from 'vs/base/common/buffer.js';
import { raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { matchesMimeType } from 'vs/base/common/dataTransfer.js';
import { Range } from 'vs/editor/common/core/range.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { DocumentPasteTriggerKind } from 'vs/workbench/api/common/extHostTypes.js';
import { resourceOf } from './texts.mjs';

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

export function createTransferEdits({ folders, ext, active, docs, providers, activate, send, request, applyEdits, selections,
  sameSelections, endpoints, versionsOfDocuments }) {
  const api = ext.ExtHostLanguageFeatures;
  const pasteSelectors = new Map(), dropSelectors = new Map(), registrations = new Map();
  const copy = createCopy(api);
  let pending, sequence = 0;

  function cancel() {
    pending?.source.cancel();
    pending = undefined;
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

  async function transfer({ readClipboard, textOnly, args, drop, automatic }) {
    cancel();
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
    const release = [];
    const selectors = drop ? dropSelectors : pasteSelectors;
    const label = drop ? 'Drop' : 'Paste';
    try {
      // Use the same consent queue as vscode.env.clipboard. An extension can
      // invoke this command too, so it must never bypass the native prompt.
      const clipboard = drop ? undefined : automatic ?? await readClipboard();
      if (!current()) return;
      const paths = drop?.paths ?? clipboard?.paths;
      const files = paths ? await transferFiles(paths, folders) : clipboard?.image && clipboardImage(clipboard.image);
      const value = clipboard?.text;
      if (!current() || (!files && !value)) return;
      const only = typeof args?.kind === 'string' ? args.kind : undefined;
      const preferences = textOnly ? ['text.plain'] : only !== undefined ? [only] :
        Array.isArray(args?.preferences) ? args.preferences.filter(v => typeof v === 'string') : undefined;
      const accepts = kind => !preferences || preferences.some(prefix => contains(prefix, kind));
      const data = files?.data ?? { items: [['text/plain', { id: randomUUID(), asString: value }]] };
      const context = { only, triggerKind: automatic ? DocumentPasteTriggerKind.Automatic : DocumentPasteTriggerKind.PasteAs };
      let items = [];
      if (!textOnly) {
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
            release.push([handle, cache]);
            return edits.map(edit => ({ handle, edit, kind: drop ? edit.kind : edit.kind?.value })).filter(item => accepts(item.kind));
          } catch (error) {
            if (current()) send({ type: 'message', level: 'warn', text: label + ' provider failed. ' + error.message });
            return [];
          }
        }));
        const groups = automatic ? await raceTimeout(fetching, 2000) : await fetching;
        if (!current()) return;
        if (!groups) {
          cancel();
          return transfer({ automatic, textOnly: true });
        }
        items = groups.flat().slice(0, 500);
      }
      if (files) items.push(...files.defaults.filter(item => accepts(item.kind)));
      else if (accepts('text.plain')) items.push({ kind: 'text.plain', edit: { title: 'Insert Plain Text', insertText: value } });
      if (!items.length) return send({ type: 'message', level: 'info', text: 'No matching paste action is available.' });
      items = ordered(items);
      let choice;
      if (automatic) {
        const preferred = Array.isArray(automatic.preferences) ? automatic.preferences : [];
        for (const prefix of preferred) {
          if (typeof prefix === 'string') choice = items.find(item => contains(prefix, item.kind));
          if (choice) break;
        }
        choice ??= items[0];
      } else if (drop?.chooses === false) {
        choice = items[0];
      } else if (preferences) {
        for (const prefix of preferences) {
          choice = items.find(item => contains(prefix, item.kind));
          if (choice) break;
        }
      } else {
        const result = await request({ type: 'pick', title: label + ' As', placeholder: 'Select ' + label + ' Action',
          items: items.map(({ edit, kind }, handle) => ({ handle, label: edit.title, description: kind })) }, token);
        if (!result.ok || !Number.isInteger(result.value)) return;
        choice = items[result.value];
      }
      if (!current() || !choice) return;
      // The editor knows more about its own text, such as columns.
      if (automatic && !files && choice.handle === undefined) return send({ type: 'defaultPaste', path, version });
      const { handle, edit } = choice;
      let resolved;
      if (registrations.get(handle)?.supportsResolve) {
        const resolving = drop ? api.$resolveDropEdit(handle, edit._cacheId, token)
          : api.$resolvePasteEdit(handle, edit._cacheId, token);
        if (automatic) {
          resolved = await raceTimeout(resolving.catch(() => undefined), 2000);
          if (!resolved && current()) {
            cancel();
            return transfer({ automatic, textOnly: true });
          }
        } else resolved = await resolving;
      }
      if (!current()) return;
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
        if (!current()) return;
        edits[index] = { ...edits[index], options: { ...options, contents: { type: 'base64', value } } };
      }
      const guard = { path, before: endpoints(before[0]), current, token };
      if (!await applyEdits(edits, versions, guard) && current()) {
        send({ type: 'message', level: 'warn', text: 'The ' + label.toLowerCase() + ' edit could not be applied.' });
      }
    } finally {
      if (pending === session) pending = undefined;
      source.dispose();
      for (const [handle, cacheId] of release) {
        const result = drop ? api.$releaseDocumentOnDropEdits(handle, cacheId) : api.$releasePasteEdits(handle, cacheId);
        result.catch(console.warn);
      }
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
      copy.unregister(handle);
      if (pasteSelectors.delete(handle)) advertise();
      dropSelectors.delete(handle);
      registrations.delete(handle);
    },
  };
}
