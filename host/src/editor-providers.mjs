import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { Position } from 'vs/editor/common/core/position.js';
import { Range } from 'vs/editor/common/core/range.js';
import { inlineHints } from './debug/inline-values.mjs';
import { createLinkedEditing } from './linked-editing.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';

const valuesCommand = '_executeInlineValueProvider';
const formatCommand = '_executeFormatOnTypeProvider';
const linkedCommand = '_executeLinkedEditingProvider';
const none = CancellationToken.None;

export function createEditorProviders(context) {
  const { ext, docs, activate, providers, active, configuration, edit, send, inlayHints, tokenKinds } = context;
  const features = ext.ExtHostLanguageFeatures;
  const values = new Map(), events = new Map();
  const formatters = new Map(), triggers = new Map();
  const linkedEditing = createLinkedEditing({ ext, docs, activate, providers, send });
  let pending, revision = 0;

  function fresh(doc) {
    const next = docs.get(doc.path);
    return next?.version === doc.version && next.languageId === doc.languageId && next.text === doc.text;
  }

  const settings = doc => documentSettings(configuration, doc);

  async function inlineValues(doc, range, frame) {
    const uri = resourceOf(doc.path);
    const start = revision;
    const lists = await Promise.all(providers(values, doc).map(async handle => {
      const items = await features.$provideInlineValues(handle, uri, range, frame, none);
      return values.has(handle) ? items ?? [] : [];
    }));
    return start === revision && fresh(doc) ? lists.flat() : [];
  }

  inlayHints.setInlineProvider(async (doc, range, positions, frame, parent) => {
    const mode = settings(doc).getValue('debug.inlineValues');
    if (mode !== 'auto' && mode !== 'on' && mode !== true) return [];
    try {
      await activate('onLanguage:' + doc.languageId);
      if (!fresh(doc) || parent.isCancellationRequested || !frame.current()) return [];
      const handles = providers(values, doc);
      if (!handles.length && mode === 'auto') return [];
      return await inlineHints({ doc, range, positions, frame, parent, handles, features,
        kinds: places => tokenKinds(doc.languageId, positions.text, places) });
    } catch (error) {
      if (!parent.isCancellationRequested) console.warn(error);
      return [];
    }
  });

  async function format(doc, pos, ch, options, token) {
    const [handle] = providers(formatters, doc);
    if (!triggers.get(handle)?.includes(ch)) return;
    if (typeof options?.tabSize !== 'number' || typeof options.insertSpaces !== 'boolean') {
      const config = settings(doc);
      const size = doc.indentation?.tabSize ?? config.getValue('editor.tabSize');
      options = {
        tabSize: Number.isInteger(size) && size > 0 ? size : 4,
        insertSpaces: doc.indentation?.insertSpaces ?? (config.getValue('editor.insertSpaces') !== false),
      };
    }
    try {
      const edits = await features.$provideOnTypeFormattingEdits(handle, resourceOf(doc.path), pos, ch, options, token);
      if (!token.isCancellationRequested && formatters.has(handle) && fresh(doc)) return edits;
    } catch (error) {
      if (!token.isCancellationRequested) console.warn(error);
    }
  }

  async function typed(path, version, position, ch) {
    pending?.dispose(true);
    const doc = docs.get(path);
    const same = point => point?.line === position.line && point.character === position.character;
    const current = () => {
      const next = docs.get(path);
      return active() === path && fresh(doc) && same(next.activePosition) && same(next.anchor ?? next.activePosition);
    };
    if (!doc || !position || doc.version !== version || !current() || ![...triggers.values()].some(t => t.includes(ch))) return;
    if (settings(doc).getValue('editor.formatOnType') !== true) return;
    const source = pending = new CancellationTokenSource();
    try {
      const pos = new Position(position.line + 1, position.character + 1);
      const edits = await format(doc, pos, ch, undefined, source.token);
      if (!edits?.length || pending !== source || !current() || settings(doc).getValue('editor.formatOnType') !== true) return;
      if (await edit(path, version, edits, { format: 'keep', selection: { before: [position, position] } })) {
        send({ type: 'signal', name: 'format' });
      }
    } finally {
      if (pending === source) pending = undefined;
      source.dispose();
    }
  }

  return {
    services: {
      $registerLinkedEditingRangeProvider: linkedEditing.register,
      $registerOnTypeFormattingSupport(handle, selector, characters) {
        formatters.set(handle, selector);
        triggers.set(handle, characters);
      },
      $registerInlineValuesProvider(handle, selector, event) {
        values.set(handle, selector);
        if (event != null) events.set(event, handle);
        inlayHints.refreshInlineValues();
      },
      $emitInlineValuesEvent(event) {
        if (events.has(event)) {
          revision++;
          inlayHints.refreshInlineValues();
        }
      },
    },
    unregister(handle) {
      linkedEditing.unregister(handle);
      formatters.delete(handle);
      triggers.delete(handle);
      if (values.delete(handle)) {
        inlayHints.refreshInlineValues();
        for (const [id, owner] of events) if (owner === handle) events.delete(id);
      }
    },
    typed, linkedEditing,
    /** What the providers have for a cell that ran. Nothing if there are none. */
    async cellValues(doc, range, context, token) {
      await activate('onLanguage:' + doc.languageId);
      const handles = providers(values, doc);
      if (!handles.length || !fresh(doc)) return;
      const uri = resourceOf(doc.path);
      const lists = await Promise.all(handles.map(handle => features.$provideInlineValues(handle, uri, range, context, token)
        .catch(error => { console.warn(error); })));
      return lists.flatMap(list => list ?? []);
    },
    api: new Set([valuesCommand, formatCommand, linkedCommand]),
    async execute(id, resource, ...args) {
      const doc = docs.at(resource);
      if (!doc) return;
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      if (!fresh(doc)) return id === formatCommand ? undefined : [];
      if (id === valuesCommand) return inlineValues(doc, ...args);
      if (id === linkedCommand) return linkedEditing.find(doc, ...args);
      return format(doc, args[0], args[1], args[2], none);
    },
  };
}
