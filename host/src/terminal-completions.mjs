import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isAbsolute } from 'node:path';
import { folderThere, terminalResources } from './terminal-resources.mjs';

const limit = 20000;
const validText = text => typeof text === 'string' && text.length <= 4096 && text.isWellFormed() &&
  !/[\x00-\x1f\x7f-\x9f\u2028\u2029]/.test(text);
const boundary = (text, pos) => Number.isSafeInteger(pos) && pos >= 0 && pos <= text.length &&
  !/[\uDC00-\uDFFF]/.test(text[pos]);
const summary = (value, most = 512) => typeof value === 'string' ? value.replace(/\s+/g, ' ').slice(0, most).toWellFormed() : '';
const prose = value => typeof value === 'string' ? value.replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, '').slice(0, 8192).toWellFormed() : '';
const kinds = new Set(['pwsh', 'cmd', 'gitbash', 'wsl', 'bash', 'zsh', 'fish']);

// Kinds as in `vscode.TerminalCompletionItemKind`.
const Kind = { File: 0, Folder: 1, Method: 2 };

/** What the shell told about its variables, or nothing. */
function variables(env) {
  if (!env || typeof env !== 'object') return;
  return Object.fromEntries(Object.entries(env).filter(([, value]) => typeof value === 'string'));
}

function itemFor(item, { commandLine, cursorIndex }, shell, provider) {
  const label = typeof item?.label === 'string' ? item.label : item?.label?.label;
  const range = item?.replacementRange;
  if (!label || !validText(label) || !Array.isArray(range) || range.length !== 2) return;
  const [start, end] = range;
  if (!boundary(commandLine, start) || !boundary(commandLine, end) || start > cursorIndex || end < cursorIndex) return;
  const documentation = item.documentation;
  const markdown = typeof documentation === 'object';
  const kind = Number.isInteger(item.kind) && item.kind >= 0 && item.kind <= 16 ? item.kind : undefined;
  return {
    label, start, end, kind, provider: 'ext:' + provider,
    detail: prose(item.detail),
    suffix: summary(item.label.detail) || undefined,
    note: summary(item.label.description) || undefined,
    documentation: prose(markdown ? documentation?.value : documentation),
    markdown: markdown && !!documentation || undefined,
    // PowerShell tells about programs as if they were commands.
    file: shell === 'pwsh' && kind === Kind.Method && start === 0 || undefined,
  };
}

// `far` is for a window with a folder of another computer. The files in the
// suggestions are those over there.
export function createTerminalCompletions({ api, emit, own, entries, active, real, activate, configuration, log, far }) {
  const providers = new Map();
  let job;
  let enabled = [];
  const setting = key => {
    const { defaults, userLocal, workspace } = configuration;
    return defaults.merge(userLocal, workspace).getValue(key);
  };
  const resources = terminalResources(setting, far);

  function cancel(term, session) {
    if (!job || job.term !== term || session != null && job.session !== session) return;
    job.source.cancel();
    job = undefined;
  }

  // The shells that someone opened ask in another way, together.
  function eligible(term) {
    return term && !term.task && !term.closed && term.user === undefined && (term.custom || term.reports?.known());
  }

  const triggers = () => [...new Set(enabled.flatMap(p => p.triggers))];

  // The workbench decides when to ask. It only has to know the providers.
  function options(term) {
    return eligible(term) && enabled.length ? { triggers: triggers() } : undefined;
  }

  // Nothing if nobody has suggestions. The shell keeps its keys then. Only
  // shells that tell about their prompts want to know.
  let shells = false;
  const announce = () => shells && own(0, 'triggers', { characters: enabled.length ? triggers() : null });

  async function wake(shell) {
    for (const kind of ['*', shell].filter(Boolean)) await activate('onTerminalShellIntegration:' + kind);
  }

  function refresh() {
    if (!providers.size && !enabled.length) return;
    const config = setting('terminal.integrated.suggest') ?? {};
    enabled = [...providers.values()].filter(p => config.enabled !== false && config.providers?.[p.id] !== false);
    const open = job;
    cancel(open?.term);
    announce();
    for (const [id, term] of entries) {
      if (id === term.id && term.opened && eligible(term)) emit(term, 'completionProviders', { options: options(term) });
    }
    // Someone still waits for an answer there.
    if (open) complete(open.term, open.event).catch(error => log('Terminal completions: ' + error.message));
  }

  function known(term) {
    if (options(term)) emit(term, 'completionProviders', { options: options(term) });
  }

  // Extensions over there know the shells of the user, and only what VS Code asks.
  const ask = (term, id, context, token) => term.own && !far
    ? api.$provideShellCompletions(id, context, { name: term.name, shell: term.shell, cwd: term.cwd, path: term.path, env: term.env, real: real(term.id)?.id }, token)
    : api.$provideTerminalCompletions(id, context, token);

  async function provide(provider, term, context, token) {
    const items = [];
    try {
      const list = await ask(term, provider.id, context, token);
      if (!list || token.isCancellationRequested) return items;
      const names = new Set();
      const append = candidates => {
        for (const candidate of candidates ?? []) {
          if (items.length >= limit) break;
          const item = itemFor(candidate, context, term.shell, provider.id);
          if (item) items.push(item);
        }
      };
      append(list.items);
      for (const { label } of items) names.add(label);
      if (list.resourceOptions) {
        const told = term.own ? term.cwd : term.reports?.folder();
        const base = far ? folderThere(far, told) : told;
        const found = await resources(list.resourceOptions, context, provider.id, term.shell, base, term.env);
        append(found?.filter(item => !names.has(item.label)));
      }
    } catch (error) {
      if (!token.isCancellationRequested) log('Terminal completions from ' + provider.owner + ': ' + error.message);
    }
    return items;
  }

  async function complete(term, event) {
    const { session, commandLine, cursorIndex, explicit } = event;
    if (!term.own && (!options(term) || !active(term)) || !Number.isSafeInteger(session) ||
        !validText(commandLine) || !boundary(commandLine, cursorIndex)) return;
    cancel(term);
    const answer = items => term.own ? own(term.id, 'completions', { session, items })
      : emit(term, 'completions', { session, items });
    if (term.reports && !term.reports.atPrompt()) return answer([]);
    const source = new CancellationTokenSource();
    const current = job = { term, session, source, event };
    try {
      const wait = explicit ? 30000 : 5000;
      const results = await raceCancellation(Promise.all(enabled.map(p =>
        raceTimeout(provide(p, term, { commandLine, cursorIndex }, source.token), wait))), source.token);
      if (current !== job || !term.own && !active(term)) return;
      answer(results?.flatMap(items => items ?? []).slice(0, limit) ?? []);
    } finally {
      if (job === current) job = undefined;
      source.dispose(true);
    }
  }

  // There is one at a time for all of them, because only one has the keyboard.
  const shell = { own: true };

  return {
    options, complete, cancel, refresh, wake, known,
    /** A shell of the workbench shows its first prompt, or asks. */
    async shellReady({ shell: name }) {
      if (!kinds.has(name) || setting('terminal.integrated.suggest.enabled') === false) return;
      await wake(name);
      shells = true;
      announce();
    },
    async completeShell(event) {
      const { id, shell: name, name: title, cwd, path, env } = event;
      if (!Number.isSafeInteger(id) || !kinds.has(name)) return;
      cancel(shell);
      const asked = shell.asked = {};
      await wake(name);
      if (shell.asked !== asked) return;
      Object.assign(shell, { id, shell: name, name: summary(title), path: typeof path === 'string' ? path : undefined,
        cwd: typeof cwd === 'string' && (far || isAbsolute(cwd)) ? cwd : undefined, env: variables(env) });
      await complete(shell, event);
    },
    cancelShell({ session }) {
      if (shell.asked) shell.asked = undefined;
      cancel(shell, session);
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
