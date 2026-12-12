import { randomUUID } from 'node:crypto';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { matchesMimeType } from 'vs/base/common/dataTransfer.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { DocumentPasteTriggerKind } from 'vs/workbench/api/common/extHostTypes.js';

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

export function createPaste({ ext, active, docs, providers, activate, send, request, applyEdits, selections,
  sameSelections, endpoints, versionsOfDocuments }) {
  const api = ext.ExtHostLanguageFeatures;
  const selectors = new Map(), registrations = new Map();
  let pending, sequence = 0;

  function cancel() {
    pending?.source.cancel();
    pending = undefined;
  }

  async function paste(readClipboard, textOnly, args) {
    cancel();
    const doc = docs.get(active());
    if (!doc) return;
    const { path, text, version, languageId } = doc;
    const before = selections(doc);
    const ranges = before.map(s => new Range(s.selectionStartLineNumber, s.selectionStartColumn, s.positionLineNumber, s.positionColumn));
    const uri = URI.file(path);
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
    try {
      // Use the same consent queue as vscode.env.clipboard. An extension can
      // invoke this command too, so it must never bypass the native prompt.
      const value = await readClipboard();
      if (!current() || !value) return;
      const only = typeof args?.kind === 'string' ? args.kind : undefined;
      const preferences = textOnly ? ['text.plain'] : only !== undefined ? [only] :
        Array.isArray(args?.preferences) ? args.preferences.filter(v => typeof v === 'string') : undefined;
      const accepts = kind => !preferences || preferences.some(prefix => contains(prefix, kind));
      const data = { items: [['text/plain', { id: randomUUID(), asString: value }]] };
      const context = { only, triggerKind: DocumentPasteTriggerKind.PasteAs };
      let items = [];
      if (!textOnly) {
        await Promise.all([activate('onLanguage:' + languageId), activate('onLanguage')]);
        if (!current()) return;
        const handles = providers(selectors, doc).filter(handle => {
          const meta = registrations.get(handle);
          return meta.supportsPaste && meta.pasteMimeTypes?.some(type => matchesMimeType(type, ['text/plain'])) &&
            (!preferences || meta.providedPasteEditKinds?.some(accepts));
        });
        session.handles = new Set(handles);
        const groups = await Promise.all(handles.map(async handle => {
          try {
            const edits = await api.$providePasteEdits(handle, ++sequence, uri, ranges, data, context, token);
            if (!edits?.length) return [];
            release.push([handle, edits[0]._cacheId[0]]);
            return edits.map(edit => ({ handle, edit, kind: edit.kind?.value })).filter(item => accepts(item.kind));
          } catch (error) {
            if (current()) send({ type: 'message', level: 'warn', text: 'Paste provider failed. ' + error.message });
            return [];
          }
        }));
        if (!current()) return;
        items = groups.flat().slice(0, 500);
      }
      if (accepts('text.plain')) items.push({ kind: 'text.plain', edit: { title: 'Insert Plain Text', insertText: value } });
      if (!items.length) return send({ type: 'message', level: 'info', text: 'No matching paste action is available.' });
      items = ordered(items);
      let choice;
      if (preferences) {
        for (const prefix of preferences) {
          choice = items.find(item => contains(prefix, item.kind));
          if (choice) break;
        }
      } else {
        const result = await request({ type: 'pick', title: 'Paste As', placeholder: 'Select Paste Action',
          items: items.map(({ edit, kind }, handle) => ({ handle, label: edit.title, description: kind })) }, token);
        if (!result.ok || !Number.isInteger(result.value)) return;
        choice = items[result.value];
      }
      if (!current() || !choice) return;
      const { handle, edit } = choice;
      const resolved = registrations.get(handle)?.supportsResolve
        ? await api.$resolvePasteEdit(handle, edit._cacheId, token) : undefined;
      if (!current()) return;
      const insertion = resolved?.insertText ?? edit.insertText;
      const literal = typeof insertion === 'string';
      // Code OSS sends {snippet} on provision and SnippetString on resolve.
      const template = literal ? insertion : insertion?.snippet ?? insertion?.value;
      if (typeof template !== 'string') throw new Error('Invalid paste edit');
      const edits = [...((resolved?.additionalEdit ?? edit.additionalEdit)?.edits ?? [])];
      if (template) {
        const body = literal ? SnippetParser.escape(template) + '$0' : template;
        edits.unshift(...ranges.map(range => ({
          resource: uri, versionId: version,
          textEdit: { range, text: body, insertAsSnippet: true, keepWhitespace: literal },
        })));
      }
      const guard = { path, before: endpoints(before[0]), current, token };
      if (!await applyEdits(edits, versions, guard) && current()) {
        send({ type: 'message', level: 'warn', text: 'The paste edit could not be applied.' });
      }
    } finally {
      if (pending === session) pending = undefined;
      source.dispose();
      for (const [handle, cacheId] of release) api.$releasePasteEdits(handle, cacheId).catch(console.warn);
    }
  }

  return {
    paste, cancel,
    services: {
      $registerPasteEditProvider(handle, selector, metadata) {
        selectors.set(handle, selector);
        registrations.set(handle, metadata);
      },
    },
    invalidate() { if (pending && !pending.current()) cancel(); },
    unregister(handle) {
      if (pending?.handles.has(handle)) cancel();
      selectors.delete(handle);
      registrations.delete(handle);
    },
  };
}
