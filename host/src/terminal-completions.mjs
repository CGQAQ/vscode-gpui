import { opendir, stat } from 'node:fs/promises';
import { homedir } from 'node:os';
import { resolve } from 'node:path';
import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { match } from 'vs/base/common/glob.js';
import { URI } from 'vs/base/common/uri.js';

const limit = 200;
const validText = text => typeof text === 'string' && text.length <= 4096 && text.isWellFormed() &&
  !/[\x00-\x1f\x7f-\x9f\u2028\u2029]/.test(text);
const boundary = (text, pos) => Number.isSafeInteger(pos) && pos >= 0 && pos <= text.length &&
  !/[\uDC00-\uDFFF]/.test(text[pos]);
const summary = value => typeof value === 'string' ? value.replace(/\s+/g, ' ').slice(0, 512).toWellFormed() : '';

function itemFor(item, { commandLine, cursorIndex }) {
  const label = typeof item?.label === 'string' ? item.label : item?.label?.label;
  const range = item?.replacementRange;
  if (!label || !validText(label) || !Array.isArray(range) || range.length !== 2) return;
  const [start, end] = range;
  if (!boundary(commandLine, start) || !boundary(commandLine, end) || start > cursorIndex || end < cursorIndex) return;
  const detail = summary(item.detail || item.label.detail || item.label.description);
  const documentation = summary(item.documentation?.value ?? item.documentation);
  const kind = Number.isInteger(item.kind) && item.kind >= 0 && item.kind <= 16 ? item.kind : undefined;
  return { label, start, end, detail, documentation, kind };
}

// Resource requests use the provider's URI, never the host process's cwd.
// Complete the final path component and leave the typed directory untouched.
async function resources(options, context, token) {
  const { cwd, showFiles, showDirectories, globPattern, pathSeparator } = options ?? {};
  if (cwd?.scheme !== 'file' || !(showFiles || showDirectories)) return [];
  const before = context.commandLine.slice(0, context.cursorIndex);
  const word = before.match(/(?:[^\s\\]|\\.)*$/u)[0];
  const split = word.lastIndexOf(pathSeparator) + 1;
  const directory = word.slice(0, split).replace(/\\(.)/gu, '$1');
  const partial = word.slice(split).replace(/\\(.)/gu, '$1').toLowerCase();
  const path = directory.startsWith('~/') ? resolve(homedir(), directory.slice(2))
    : resolve(URI.revive(cwd).fsPath, directory);
  const replacementRange = [before.length - word.length + split, before.length];
  const items = [];
  const dir = await opendir(path);
  for await (const entry of dir) {
    if (token.isCancellationRequested || items.length >= limit) break;
    if (!entry.name.toLowerCase().startsWith(partial) || !validText(entry.name)) continue;
    if (globPattern && !match(globPattern, entry.name)) continue;
    const link = entry.isSymbolicLink();
    const type = link ? await stat(resolve(path, entry.name)).catch(() => undefined) : entry;
    const folder = type?.isDirectory();
    if (!(folder ? showDirectories : showFiles && type?.isFile())) continue;
    const name = pathSeparator === '/' ? entry.name.replace(/[^\p{L}\p{N}_./-]/gu, '\\$&') : entry.name;
    items.push({ label: name + (folder ? pathSeparator : ''), replacementRange,
      kind: (link ? 8 : 0) + Number(folder), detail: folder ? 'Folder' : 'File' });
  }
  return items.sort((a, b) => a.label.localeCompare(b.label));
}

export function createTerminalCompletions({ api, emit, entries, active, configuration, log }) {
  const providers = new Map();
  let job;
  let enabled = [];
  let settings;

  function cancel(term, session) {
    if (!job || job.term !== term || session != null && job.session !== session) return;
    job.source.cancel();
    job = undefined;
  }

  function eligible(term) {
    return term && !term.task && !term.closed && (term.custom || term.integration);
  }

  function options(term) {
    return eligible(term) && enabled.length ? settings : undefined;
  }

  function refresh() {
    if (!providers.size && !enabled.length) return;
    const { defaults, userLocal, workspace } = configuration;
    const config = defaults.merge(userLocal, workspace).getValue('terminal.integrated.suggest') ?? {};
    enabled = [...providers.values()].filter(p => config.enabled !== false && config.providers?.[p.id] !== false);
    const quick = config.quickSuggestions;
    settings = {
      triggers: config.suggestOnTriggerCharacters === true ? [...new Set(enabled.flatMap(p => p.triggers))] : [],
      commands: quick === true || quick?.commands === 'on',
      arguments: quick === true || quick?.arguments === 'on',
    };
    cancel(job?.term);
    for (const [id, term] of entries) {
      if (id === term.id && term.opened && eligible(term)) emit(term, 'completionProviders', { options: options(term) });
    }
  }

  async function provide(provider, context, token) {
    const items = [];
    try {
      const list = await api.$provideTerminalCompletions(provider.id, context, token);
      if (!list || token.isCancellationRequested) return items;
      const append = candidates => {
        for (const candidate of candidates) {
          if (items.length >= limit) break;
          const item = itemFor(candidate, context);
          if (item) items.push(item);
        }
      };
      append(list.items ?? []);
      if (list.resourceOptions && items.length < limit) append(await resources(list.resourceOptions, context, token));
    } catch (error) {
      if (!token.isCancellationRequested) log('Terminal completions from ' + provider.owner + ': ' + error.message);
    }
    return items;
  }

  async function complete(term, { session, commandLine, cursorIndex, trigger }) {
    if (!options(term) || !active(term) || !Number.isSafeInteger(session) ||
        !validText(commandLine) || !boundary(commandLine, cursorIndex)) return;
    cancel(term);
    if (term.integration && !term.integration.atPrompt()) return emit(term, 'completions', { session, items: [] });
    const prefix = commandLine.slice(0, cursorIndex);
    const selected = trigger ? enabled.filter(p => p.triggers.some(c => settings.triggers.includes(c) && prefix.endsWith(c))) : enabled;
    const source = new CancellationTokenSource();
    const current = job = { term, session, source };
    try {
      const results = await raceTimeout(raceCancellation(Promise.all(selected.map(p =>
        provide(p, { commandLine, cursorIndex }, source.token))), source.token), 5000, () => source.cancel());
      if (current !== job || !active(term)) return;
      const items = results?.flat().slice(0, limit) ?? [];
      emit(term, 'completions', { session, items });
    } finally {
      if (job === current) job = undefined;
      source.dispose();
    }
  }

  return {
    options, complete, cancel, refresh,
    trigger(term) {
      if (options(term)) emit(term, 'triggerSuggest');
    },
    service: {
      $registerCompletionProvider(id, owner, ...characters) {
        const triggers = characters.filter(c => c && validText(c));
        providers.set(id, { id, owner, triggers });
        refresh();
      },
      $unregisterCompletionProvider(id) {
        if (providers.delete(id)) refresh();
      },
    },
  };
}
