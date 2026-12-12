import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { HierarchicalKind } from 'vs/base/common/hierarchicalKind.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { Selection } from 'vs/editor/common/core/selection.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { DEFAULT_WORD_REGEXP, getWordAtText } from 'vs/editor/common/core/wordHelper.js';
import { filtersAction, mayIncludeActionsOfKind } from 'vs/editor/contrib/codeAction/common/types.js';
import { ReferencesModel } from 'vs/editor/contrib/gotoSymbol/browser/referencesModel.js';
import { structuralDiff } from './structural-diff.mjs';

// Keep the provider that prepared the location first when asking for edits.
// Providers without prepareRename fall back to the editor's default word.
export async function prepareLocation(features, canPrepare, handles, uri, pos, doc, token) {
  const rejected = [];
  for (const [index, handle] of handles.entries()) {
    if (!canPrepare.has(handle) || token.isCancellationRequested) break;
    const location = await features.$resolveRenameLocation(handle, uri, pos, token);
    if (location?.text) return { ...location, index };
    if (location?.rejectReason) rejected.push(location.rejectReason);
  }
  const line = doc.text.split(/\r\n?|\n/)[pos.lineNumber - 1] ?? '';
  const word = getWordAtText(pos.column, DEFAULT_WORD_REGEXP, line, 0);
  const range = word ? new Range(pos.lineNumber, word.startColumn, pos.lineNumber, word.endColumn)
    : Range.fromPositions(pos);
  return { range, text: word?.word ?? '', index: 0, rejectReason: rejected.join('\n') };
}

// A Selection carries anchor direction. Plain ranges instead use the
// model's clipping rules, including outward rounding around surrogate pairs.
function actionRange(doc, range) {
  if (Selection.isISelection(range)) return range;
  if (!Range.isIRange(range)) throw new Error('Expected a code action range');
  const positions = new PositionOffsetTransformer(doc.text);
  let start = positions.getOffset(Range.getStartPosition(range));
  let end = positions.getOffset(Range.getEndPosition(range));
  if (/[\uDC00-\uDFFF]/.test(doc.text[end])) end += start === end ? -1 : 1;
  if (/[\uDC00-\uDFFF]/.test(doc.text[start])) start--;
  return Range.fromPositions(positions.getPosition(start), positions.getPosition(end));
}

const priority = action => (action.isAI ? 4 : 0) + (action.diagnostics?.length ? 0 : 2) + (action.isPreferred ? 0 : 1);

async function provideActions(features, providers, handles, uri, range, only, count, token) {
  const filter = { includeSourceActions: true, include: typeof only === 'string' ? new HierarchicalKind(only) : undefined };
  const lists = [];
  try {
    const groups = await Promise.all(handles.map(async handle => {
      const kinds = providers.kinds.get(handle);
      if (kinds && !kinds.some(kind => mayIncludeActionsOfKind(filter, new HierarchicalKind(kind)))) return [];
      try {
        const list = await features.$provideCodeActions(handle, uri, range, { only, trigger: 1 }, token);
        if (!list) return [];
        lists.push([handle, list.cacheId]);
        return list.actions.filter(action => !action.disabled && filtersAction(filter, action))
          .map(action => ({ action, handle }));
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
        return [];
      }
    }));
    if (token.isCancellationRequested) return [];
    const entries = groups.flat().sort((a, b) => priority(a.action) - priority(b.action));
    await Promise.all(entries.slice(0, Math.max(0, count ?? 0)).map(async ({ action, handle }) => {
      if (action.edit || !action.cacheId || !providers.resolve.has(handle)) return;
      try {
        const resolved = await features.$resolveCodeAction(handle, action.cacheId, token);
        action.edit = resolved.edit;
        action.command = resolved.command ?? action.command;
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
    }));
    return entries.map(entry => entry.action);
  } finally {
    // The upstream command converter needs the original extension arguments
    // in its cache until it has revived the RPC reply (including legacy Commands).
    const release = () => {
      for (const [handle, id] of lists) features.$releaseCodeActions(handle, id).catch(console.warn);
    };
    if (token.isCancellationRequested) release();
    else if (lists.length) setTimeout(release, 100).unref();
  }
}

export function createProviderCommands({
  features, docs, virtual, providers, registries, activate, open, configuration,
  query, renameEdits, prepareRename, actionProviders,
}) {
  const pending = new Set();
  async function snapshot(resource) {
    const uri = URI.revive(resource);
    const local = uri.scheme === 'file';
    if (local) await open(uri, false, { background: true });
    else await virtual.open(uri);
    const read = () => local ? docs.get(uri.fsPath) : virtual.get(uri.toString());
    const doc = { ...read(), uri };
    const fresh = () => {
      const next = read();
      return !!next && !next.expired && next.model === doc.model && next.version === doc.version
        && next.languageId === doc.languageId && next.text === doc.text;
    };
    return { doc, fresh };
  }

  async function execute(feature, [resource, pos, arg, count], recursive) {
    const rename = feature === 'renameSymbol' || feature === 'prepareRename';
    const diff = feature === 'structuralDiff';
    const empty = rename || diff ? undefined : [];
    const first = await snapshot(resource);
    const target = diff ? await snapshot(pos) : first;
    const { doc } = target;
    const registry = registries[rename ? 'renameSymbol' : feature];
    const source = new CancellationTokenSource();
    const session = { source, fresh: () => first.fresh() && target.fresh(), handles: [] };
    pending.add(session);
    const { token } = source;
    async function provide() {
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      if (!session.fresh() || token.isCancellationRequested) return empty;
      const handles = session.handles = providers(registry, doc, recursive);
      const uri = doc.uri;
      if (diff) return structuralDiff(features, handles, first.doc, doc, configuration, token);
      if (feature === 'codeAction') {
        return provideActions(features, actionProviders, handles, uri, actionRange(doc, pos), arg, count, token);
      }
      if (rename) {
        const location = await prepareLocation(features, prepareRename, handles, uri, pos, doc, token);
        if (location.rejectReason) throw new Error(location.rejectReason);
        if (feature === 'prepareRename') return { range: location.range, text: location.text };
        return renameEdits(handles.slice(location.index), uri, pos, arg, token);
      }
      const results = await query(feature, handles, uri, pos, token);
      if (feature === 'hover' || !results.length) return results;
      const model = new ReferencesModel(results.map(link => ({ ...link, uri: URI.revive(link.uri) })), '');
      try { return model.references.map(ref => ref.link); }
      finally { model.dispose(); }
    }
    try {
      const result = await raceCancellation(provide(), token, empty);
      return session.fresh() && !token.isCancellationRequested ? result : empty;
    } finally {
      pending.delete(session);
      source.dispose();
    }
  }
  return {
    execute,
    invalidate() { for (const s of pending) if (!s.fresh()) s.source.cancel(); },
    cancel() { for (const s of pending) s.source.cancel(); },
    unregister(handle) { for (const s of pending) if (s.handles.includes(handle)) s.source.cancel(); },
  };
}
