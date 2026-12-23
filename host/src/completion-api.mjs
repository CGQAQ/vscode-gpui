import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { CompletionTriggerKind } from 'vs/editor/common/languages.js';
import { inflate, order } from './completion-items.mjs';

const none = CancellationToken.None;

export function createCompletionApi({ features, docs, activate, gather, resolvable }) {
  return async (resource, position, triggerCharacter, itemResolveCount) => {
    const uri = URI.revive(resource);
    const doc = uri?.scheme === 'file' && docs.get(uri.fsPath);
    if (!doc) throw new Error('Completion queries require an open local document');
    await activate('onLanguage:' + doc.languageId);
    const positions = new PositionOffsetTransformer(doc.text);
    let offset = positions.getOffset(position);
    if (/[\uDC00-\uDFFF]/.test(doc.text[offset])) offset--;
    const { lineNumber, column } = positions.getPosition(offset);
    // Explicit API requests pass the trigger to every provider at the
    // best matching priority, even if it did not register that character.
    const context = {
      triggerKind: triggerCharacter ? CompletionTriggerKind.TriggerCharacter : CompletionTriggerKind.Invoke,
      triggerCharacter: triggerCharacter ?? undefined,
    };
    const lists = [];
    try {
      // CompletionOptions.default places snippets last and resolves the
      // first N suggestions *after* sorting the merged list.
      const results = order(await gather(doc, { lineNumber, column }, { context, token: none, lists }), 'bottom');
      const count = Math.min(results.length, Math.max(0, Math.ceil(itemResolveCount ?? 0)));
      await Promise.allSettled(results.slice(0, count).map(async entry => {
        if (!entry.id || !resolvable.has(entry.source)) return;
        const resolved = await features.$resolveCompletionItem(entry.source, entry.id, none);
        if (resolved) entry.item = inflate(resolved, entry.item.range);
      }));
      return { suggestions: results.map(entry => entry.item), incomplete: results.some(entry => entry.incomplete) };
    } finally {
      // Keep this query independent from any interactive completion session.
      // As in suggest.ts, let extHostApiCommands recover cached arguments
      // before releasing the lists that own them.
      if (lists.length) setTimeout(() => {
        for (const { handle, id } of lists) features.$releaseCompletionItems(handle, id).catch(console.warn);
      }, 100).unref();
    }
  };
}
