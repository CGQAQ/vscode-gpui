import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { score } from 'vs/editor/common/languageSelector.js';
import { CompletionItemKind, CompletionTriggerKind } from 'vs/editor/common/languages.js';
import { ISuggestDataDtoField as field, ISuggestResultDtoField as list } from 'vs/workbench/api/common/extHost.protocol.js';

const none = CancellationToken.None;
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const labelOf = item => item.label.label ?? item.label;

// Match MainThreadLanguageFeatures._inflateSuggestDto. The upstream API
// converter needs the original template, both ranges and the command cache
// identity, none of which should be replaced by a native menu preview.
function inflate(dto, range) {
  const label = dto[field.label];
  const text = label.label ?? label;
  const id = dto[field.commandId];
  const ident = dto[field.commandIdent];
  const chars = dto[field.commitCharacters];
  return {
    label, kind: dto[field.kind] ?? CompletionItemKind.Property, tags: dto[field.kindModifier],
    detail: dto[field.detail], documentation: dto[field.documentation],
    sortText: dto[field.sortText] || text, filterText: dto[field.filterText], preselect: dto[field.preselect],
    insertText: dto[field.insertText] ?? text, insertTextRules: dto[field.insertTextRules],
    range: dto[field.range] ?? range, additionalTextEdits: dto[field.additionalTextEdits],
    commitCharacters: chars ? Array.from(chars) : undefined,
    command: id ? { id, title: '', $ident: ident, arguments: ident ? [ident] : dto[field.commandArguments] } : undefined,
  };
}

// The API command uses CompletionOptions.default, which places snippets
// last and resolves the first N suggestions *after* sorting the merged list.
function order({ item: a }, { item: b }) {
  return Number(a.kind === CompletionItemKind.Snippet) - Number(b.kind === CompletionItemKind.Snippet) ||
    compare(a.sortText.toLowerCase(), b.sortText.toLowerCase()) ||
    compare(labelOf(a), labelOf(b)) || a.kind - b.kind;
}

export function createCompletionApi({ features, docs, activate, providers, registry, resolvable, snippetFiles, snippetSuggestions }) {
  return async (resource, position, triggerCharacter, itemResolveCount) => {
    const uri = URI.revive(resource);
    const doc = uri?.scheme === 'file' && docs.get(uri.fsPath);
    if (!doc) throw new Error('Completion queries require an open local document');
    await activate('onLanguage:' + doc.languageId);
    const positions = new PositionOffsetTransformer(doc.text);
    let offset = positions.getOffset(position);
    if (/[\uDC00-\uDFFF]/.test(doc.text[offset])) offset--;
    const pos = positions.getPosition(offset);
    const context = {
      triggerKind: triggerCharacter ? CompletionTriggerKind.TriggerCharacter : CompletionTriggerKind.Invoke,
      triggerCharacter: triggerCharacter ?? undefined,
    };
    const results = [], lists = [];
    let incomplete = false;
    try {
      // Explicit API requests pass the trigger to every provider at the
      // best matching priority, even if it did not register that character.
      const groups = Map.groupBy(providers(registry, doc), handle => score(registry.get(handle), uri, doc.languageId, true));
      for (const handles of groups.values()) {
        const responses = await Promise.allSettled(handles.map(handle =>
          features.$provideCompletionItems(handle, uri, pos, context, none)));
        for (const [i, response] of responses.entries()) {
          if (response.status === 'rejected' || !response.value) continue;
          const handle = handles[i], data = response.value;
          if (typeof data.x === 'number') lists.push([handle, data.x]);
          for (const dto of data[list.completions]) {
            if (typeof (dto[field.label]?.label ?? dto[field.label]) !== 'string') continue;
            results.push({ handle, id: dto.x, item: inflate(dto, data[list.defaultRanges]) });
            incomplete ||= !!data[list.isIncomplete];
          }
        }
        if (results.length) break;
      }
      const snippets = await snippetFiles(doc.languageId, doc.path);
      const leading = doc.text.slice(offset - pos.column + 1, offset);
      for (const s of snippetSuggestions(snippets, leading, { line: pos.lineNumber - 1, character: pos.column - 1 })) {
        if (triggerCharacter && !s.label.toLowerCase().startsWith(triggerCharacter.toLowerCase())) continue;
        results.push({ item: inflate({ ...s.dto, [field.label]: s.label, [field.detail]: s.detail }, s.range) });
      }
      results.sort(order);
      const count = Math.min(results.length, Math.max(0, Math.ceil(itemResolveCount ?? 0)));
      await Promise.allSettled(results.slice(0, count).map(async entry => {
        if (!entry.id || !resolvable.has(entry.handle)) return;
        const resolved = await features.$resolveCompletionItem(entry.handle, entry.id, none);
        if (resolved) entry.item = inflate(resolved, entry.item.range);
      }));
      return { suggestions: results.map(entry => entry.item), incomplete };
    } finally {
      // Keep this query independent from any interactive completion session.
      // As in suggest.ts, let extHostApiCommands recover cached arguments
      // before releasing the lists that own them.
      if (lists.length) setTimeout(() => {
        for (const [handle, id] of lists) features.$releaseCompletionItems(handle, id).catch(console.warn);
      }, 100).unref();
    }
  };
}
