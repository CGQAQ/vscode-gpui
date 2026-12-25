// One suggestion list at a time. The native editor filters it while someone
// types, asks again with the parts of the list that still hold, and accepts
// an entry by its number. Extensions keep the data of the entries meanwhile.
import { setTimeout as delay } from 'node:timers/promises';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { fuzzyScore } from 'vs/base/common/filters.js';
import { Position } from 'vs/editor/common/core/position.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { CompletionItemInsertTextRule as Rule, CompletionItemKind, CompletionItemTag, CompletionTriggerKind } from 'vs/editor/common/languages.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { completionEdit } from './completion-edit.mjs';
import { createCompletionApi } from './completion-api.mjs';
import { createSuggestionSources, hiddenKinds, inflate, labelOf, lineAt, order, showsDeprecated, SNIPPETS } from './completion-items.mjs';
import { documentSettings } from './settings.mjs';
import { suggestionColor } from './suggestion-color.mjs';

const limit = 10_000;
// A slower answer about an entry does not hold up its text.
const patience = 300, slow = Symbol('slow');
const start = { line: 0, character: 0 };
const triggerSuggest = 'editor.action.triggerSuggest';
const equal = (a, b) => a.line === b.line && a.character === b.character;
const offsetAt = (text, { line, character }) => new PositionOffsetTransformer(text).getOffset(new Position(line + 1, character + 1));
const text = (value, length) => typeof value === 'string' && value ? value.slice(0, length).toWellFormed() : undefined;

// The columns of an entry, or nothing if it does not fit its line. Like Code
// OSS, stop at the end of the line, where some snippets reach further.
function columns({ item, asked }, line, length) {
  const { insert = item.range, replace = item.range } = item.range ?? {};
  if (!labelOf(item) || !insert || !replace) return;
  const lines = [insert.startLineNumber, insert.endLineNumber, replace.startLineNumber, replace.endLineNumber];
  if (lines.some(value => value !== line + 1) || insert.startColumn !== replace.startColumn) return;
  const [first, end, replaceEnd] = [insert.startColumn, insert.endColumn, replace.endColumn].map(column => Math.min(column - 1, length));
  if (![first, end, replaceEnd].every(Number.isSafeInteger) || first < 0 || first > asked || end < asked || replaceEnd < end) return;
  return { start: first, end, replace: replaceEnd };
}

function wire(id, entry, { start, end, replace }, canResolve, indent) {
  const { item, asked, incomplete } = entry, label = labelOf(item);
  const { detail, description } = typeof item.label === 'object' ? item.label : {};
  const snippet = !!(item.insertTextRules & Rule.InsertAsSnippet);
  const insert = String(item.insertText).slice(0, 1024).toWellFormed();
  // Grey text at the cursor shows what an entry looks like in its line.
  let plain;
  if (indent !== undefined) {
    const { insertText } = item, shown = snippet ? SnippetParser.asInsertText(insertText) : insertText;
    plain = text(shown.replace(/\r\n|\r|\n/g, '\n' + (item.insertTextRules & Rule.KeepWhitespace ? '' : indent)), 8192);
    if (plain === insert) plain = undefined;
  }
  return {
    id, label: label.slice(0, 512).toWellFormed(), start, asked, end: end === asked ? undefined : end, replace: replace === end ? undefined : replace,
    suffix: text(detail, 512), note: text(description, 512), detail: text(item.detail, 1024), kind: item.kind,
    filter: item.filterText === label ? undefined : text(item.filterText, 1024),
    insert: item.insertText === label ? undefined : insert, plain,
    snippet: snippet || undefined, clipboard: snippet && SnippetParser.guessNeedsClipboard(item.insertText) || undefined,
    color: item.kind === CompletionItemKind.Color ? suggestionColor(label, item) : undefined,
    commit: item.commitCharacters?.filter(value => [...value].length === 1).join('') || undefined,
    deprecated: item.tags?.includes(CompletionItemTag.Deprecated) || undefined,
    preselect: item.preselect === true || undefined, incomplete: incomplete || undefined,
    edits: !!item.additionalTextEdits || undefined,
    more: canResolve || !!item.documentation || undefined,
  };
}

export function createCompletions({ ext, docs, active, activate, providers, request, send, execute, applyEdits, snippetFiles, snippetContext, configuration, lookup, usesInline }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const triggers = new Map();
  const names = new Map();
  const resolvable = new Set();
  const settingsOf = (doc, defaults = configuration.defaults) => {
    const values = documentSettings({ ...configuration, defaults }, { path: doc.path, languageId: doc.languageId });
    return key => values.getValue(key);
  };
  // Without the usual values, only those are left that somebody set.
  const ownSettings = doc => settingsOf(doc, configuration.userLocal);
  const { gather, prefixed } = createSuggestionSources({
    features, docs, providers, registry, snippetFiles, lookup, usesInline, setting: (doc, key) => settingsOf(doc)(key),
  });
  // `current` is the last question. `list` has all entries that can be
  // accepted, and `kept` those that Tab can still go through afterwards.
  let current, list, kept, requested, accepting, number = 0;
  // Which characters were last reported, and for what.
  let revision = 0, reported = '', planned;

  // Typing one of these asks for suggestions. The native editor has to know
  // them, because a question for every other character would be wasted.
  function report() {
    const doc = docs.get(active());
    if (!doc) return;
    const key = JSON.stringify([doc.path, doc.languageId, revision]);
    if (key === reported) return;
    reported = key;
    const characters = new Set(providers(registry, doc).flatMap(handle => [...triggers.get(handle) ?? []]));
    send({ type: 'completionCharacters', path: doc.path, characters: [...characters].filter(value => [...value].length === 1).join('') });
  }

  function release(own, lists = own.lists.splice(0)) {
    if (!lists.length) return;
    for (const { handle, id } of lists) features.$releaseCompletionItems(handle, id).catch(console.warn);
  }
  function discard(own) {
    if (!own || own.busy) return;
    own.source.cancel();
    own.source.dispose();
    release(own);
  }

  function cancel() {
    current?.source.cancel();
    current = undefined;
    const old = [list, kept];
    list = kept = undefined;
    old.forEach(discard);
  }

  const newList = (path, languageId) => ({
    path, languageId, lists: [], entries: new Map(), sources: new Map(), round: 0, source: new CancellationTokenSource(),
  });

  // Which sources a question goes to and which of the shown entries stay.
  function question({ trigger, character, reuse, only }, handles, previous) {
    const context = { triggerKind: CompletionTriggerKind.Invoke };
    const without = sources => new Map([...previous].filter(([source]) => !sources.has(source)));
    if (trigger === 'character') {
      const wanted = new Set(handles.filter(handle => triggers.get(handle)?.has(character)));
      if (!wanted.size) return;
      wanted.add(SNIPPETS);
      if (requested?.size) requested = new Set([...requested, ...wanted]);
      return { context: { triggerKind: CompletionTriggerKind.TriggerCharacter, triggerCharacter: character }, only: wanted, reuse: without(wanted) };
    }
    if (trigger === 'incomplete') {
      const wanted = new Set([...previous].filter(([, entries]) => entries[0]?.incomplete).map(([source]) => source));
      return { context: { triggerKind: CompletionTriggerKind.TriggerForIncompleteCompletions }, only: wanted, reuse: without(wanted) };
    }
    return { context, only: only === 'requested' ? requested : undefined, reuse: reuse ? previous : new Map() };
  }

  // Too many suggestions would slow down typing. Keep the best ones for what
  // was typed so far, and ask again with every further letter.
  function shorten(entries, line) {
    if (entries.length <= limit) return entries;
    const rank = ({ item, asked }) => {
      const from = (item.range.insert ?? item.range).startColumn - 1;
      const word = line.slice(from, asked).trimStart(), filter = item.filterText ?? labelOf(item);
      return word ? fuzzyScore(word, word.toLowerCase(), 0, filter, filter.toLowerCase(), 0)?.[0] ?? -Infinity : 0;
    };
    const best = entries.map((entry, index) => [rank(entry), index]).sort(([a, i], [b, j]) => b - a || i - j).slice(0, limit);
    return best.sort(([, i], [, j]) => i - j).map(([, index]) => Object.assign(entries[index], { incomplete: true }));
  }

  async function complete(event) {
    const { path, version, position, session, anchor = position, retrigger = false } = event;
    const doc = docs.get(path);
    const none = () => send({ type: 'completions', session, path, version, none: true, items: [] });
    if (!doc || doc.version !== version) return none();
    current?.source.cancel();
    const own = retrigger && list?.path === path && list.languageId === doc.languageId ? list : newList(path, doc.languageId);
    if (own !== list) {
      cancel();
      list = own;
    }
    const line = lineAt(doc.text, position.line);
    // The letter behind the cursor, to notice text that typing adds before it.
    const behind = { at: position.character < line.length ? offsetAt(doc.text, position) : undefined };
    const state = current = { session, path, behind, source: new CancellationTokenSource() };
    const token = state.source.token;
    const lists = [];
    try {
      // Generic providers such as Emmet can still be registering when a
      // completion is requested on the first line.
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      if (current !== state) return;
      const setting = settingsOf(doc), chosen = ownSettings(doc);
      let entries;
      if (event.only === 'prefix') {
        entries = await prefixed(doc, [anchor, position]);
      } else {
        const ask = question(event, providers(registry, doc), own.sources);
        if (!ask) return none();
        if (!retrigger) requested = ask.only;
        state.asking = true;
        entries = await gather(doc, { lineNumber: position.line + 1, column: position.character + 1 }, {
          ...ask, token, lists, hidden: hiddenKinds(setting, chosen), deprecated: showsDeprecated(setting, chosen),
        });
        order(entries, setting('editor.snippetSuggestions'));
      }
      if (current !== state) return;
      const round = ++own.round;
      for (const item of lists.splice(0)) own.lists.push(Object.assign(item, { round }));
      const items = [], indent = event.plain ? /^[ \t]*/.exec(line)[0].slice(0, position.character) : undefined;
      own.sources = Map.groupBy(entries, entry => entry.source);
      for (const entry of shorten(entries.filter(entry => entry.fits ??= columns(entry, position.line, line.length)), line)) {
        entry.id_ ??= ++number;
        entry.round = round;
        own.entries.set(entry.id_, entry);
        items.push(wire(entry.id_, entry, entry.fits, resolvable.has(entry.source), indent));
      }
      // The previous list can still be on screen for a moment.
      for (const [id, entry] of own.entries) if (entry.round < round - 1) own.entries.delete(id);
      const needed = new Set([...own.entries.values()].map(entry => entry.list));
      const old = own.lists.filter(item => item.round < round - 1 && !needed.has(item));
      own.lists = own.lists.filter(item => !old.includes(item));
      release(own, old);
      own.line = position.line;
      own.behind = behind;
      send({ type: 'completions', session, path, version, items });
    } finally {
      state.source.dispose();
      release(own, lists);
    }
  }

  function resolve(own, entry) {
    if (!entry.id || !resolvable.has(entry.source)) return;
    return entry.resolving ??= features.$resolveCompletionItem(entry.source, entry.id, own.source.token).then(dto => {
      if (!dto) return;
      // The label and its place stay. Keep what the resolver leaves out.
      const { detail, documentation, additionalTextEdits, command, insertText, insertTextRules } = inflate(dto, entry.item.range);
      for (const [key, value] of Object.entries({ detail, documentation, additionalTextEdits, command, insertText, insertTextRules })) {
        if (value !== undefined) entry.item[key] = value;
      }
    }, error => {
      if (!own.source.token.isCancellationRequested) console.warn(error);
    });
  }

  const find = id => [list, kept].find(own => own?.entries.has(id));

  async function details({ session, id }) {
    const own = find(id), entry = own?.entries.get(id);
    if (!entry) return;
    await resolve(own, entry);
    if (own.source.token.isCancellationRequested) return;
    const { item, source } = entry, { documentation } = item;
    send({
      type: 'completionDetails', session, id, detail: text(item.detail, 64 * 1024), sort: item.sortText, source: names.get(source) ?? source,
      ...typeof documentation === 'string' ? { text: text(documentation, 1024 * 1024) } : { markdown: text(documentation?.value, 1024 * 1024) },
    });
  }

  async function accept({ session, id, version, position, anchor = position, alternative, keep, clipboard }) {
    const own = find(id), entry = own?.entries.get(id);
    if (!entry || own.busy) return send({ type: 'completionDropped', session });
    // The list is closed now. A new question can come before this is done.
    current?.source.cancel();
    current = undefined;
    if (own === list) list = undefined;
    if (own === kept) kept = undefined;
    own.busy = true;
    const turn = own.turn = (own.turn ?? 0) + 1;
    const { path } = own;
    const fresh = () => {
      const doc = docs.get(path);
      return path === active() && doc?.version === version && doc.languageId === own.languageId &&
        equal(position, doc.activePosition ?? doc.anchor ?? start) && equal(anchor, doc.anchor ?? start) ? doc : undefined;
    };
    const running = accepting = { own, fresh };
    let later;
    try {
      if (!fresh()) return;
      const resolving = resolve(own, entry);
      const waits = await Promise.race([resolving, delay(patience, slow, { ref: false })]) === slow;
      const { item, asked, fits } = entry;
      const doc = fresh();
      if (!doc || position.line !== own.line) return;
      const replace = (settingsOf(doc)('editor.suggest.insertMode') === 'replace') !== (alternative === true);
      const { at } = own.behind;
      const added = at === undefined ? lineAt(doc.text, position.line).length - position.character
        : Math.max(0, at - offsetAt(doc.text, position));
      const edit = completionEdit({
        text: doc.text, path, item, snippetContext, clipboard, asked: { line: position.line, character: asked },
        selections: [[anchor, position], ...doc.secondary ?? []],
        before: position.character - fits.start, after: (replace ? fits.replace : fits.end) - asked + added,
      });
      // The native editor publishes the new text and caret before the ACK.
      running.applying = true;
      const { command, additionalTextEdits } = item;
      const { ok } = await request({ type: 'completionEdit', session, path, version, ...edit });
      if (!ok) return;
      if (item.snippet) snippetFiles.use(item.snippet);
      if (additionalTextEdits?.length) {
        const count = additionalTextEdits.length;
        send({ type: 'announce', text: `Accepting '${labelOf(item)}' made ${count} additional edit${count === 1 ? '' : 's'}` });
      }
      if (waits && !additionalTextEdits) later = resolving.then(() => own.turn === turn ? addLater(own, item, doc.text) : undefined);
      if (!command) return;
      if (command.id === triggerSuggest) send({ type: 'triggerSuggest', automatic: true });
      else await execute(command.id, command.arguments);
    } finally {
      // Keys that were typed meanwhile wait for an answer.
      if (!running.applying) send({ type: 'completionDropped', session });
      if (accepting === running) accepting = undefined;
      own.busy = false;
      if (keep && !kept) kept = own;
      else if (later) later.catch(console.warn).finally(() => discard(own));
      else discard(own);
    }
  }

  // Imports that a slow extension adds can still go in front of everything
  // that changed since. Other places may have moved.
  async function addLater({ path }, { additionalTextEdits: edits }, before) {
    const doc = docs.get(path);
    if (!edits?.length || !doc) return;
    let same = 0;
    while (same < before.length && before[same] === doc.text[same]) same++;
    const lines = before.slice(0, same).split('\n');
    const [last, columns] = [lines.length, lines.at(-1).length + 1];
    if (edits.some(({ range: { endLineNumber: line, endColumn } }) => line > last || (line === last && endColumn > columns))) return;
    await applyEdits(path, doc.version, edits);
  }

  // A provider that comes or goes changes an open list.
  function changed() {
    revision++;
    planned ??= setImmediate(() => {
      planned = undefined;
      report();
    });
    if (current ? current.asking : list) send({ type: 'completionsChanged' });
  }

  return {
    complete, accept, cancel, details,
    execute: createCompletionApi({ features, docs, activate, gather, resolvable }),
    dismiss({ session }) { if (!current || current.session <= session) cancel(); },
    // Other places can change with the one that has the cursor.
    changed(path, changes) {
      const all = [current, list, kept].filter(own => own?.path === path).map(own => own.behind);
      const marks = new Set(all.filter(mark => mark?.at !== undefined));
      if (!marks.size) return;
      for (const { rangeOffset: first, rangeLength: length, text } of changes()) {
        for (const mark of marks) {
          if (first + length <= mark.at) mark.at += text.length - length;
          else if (first < mark.at) mark.at = Math.min(mark.at, first + text.length);
        }
      }
    },
    invalidate() {
      report();
      // Nobody needs the details for an edit that no longer fits.
      if (accepting && !accepting.applying && !accepting.fresh()) accepting.own.source.cancel();
      if (list && (list.path !== active() || docs.get(list.path)?.languageId !== list.languageId)) cancel();
    },
    async prefixes({ path }) {
      const doc = docs.get(path);
      if (!doc) return;
      const { languageId } = doc, snippets = await snippetFiles(languageId, path);
      send({ type: 'snippetPrefixes', path, languageId, prefixes: [...new Set(snippets.map(({ prefix }) => prefix).filter(Boolean))] });
    },
    register(handle, selector, triggerCharacters, canResolve, extensionId) {
      registry.set(handle, selector);
      triggers.set(handle, new Set(triggerCharacters));
      names.set(handle, `${extensionId?.value ?? extensionId}(${triggerCharacters.join('')})`);
      if (canResolve) resolvable.add(handle);
      changed();
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      triggers.delete(handle);
      names.delete(handle);
      resolvable.delete(handle);
      changed();
    },
  };
}
