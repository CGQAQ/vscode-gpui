import { stripVTControlCharacters } from 'node:util';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { say } from './words.mjs';

// Retain just the ends of the stream. PTY data has logical newlines, not
// the viewport wraps. Drop truncated edge rows instead of matching fragments.
const limit = 128 * 1024;
function outputBuffer(selectors, line) {
  const matches = [];
  for (const selector of selectors.values()) {
    const command = line.match(selector.command);
    if (command) matches.push({ selector, command });
  }
  if (!matches.length) return;

  const top = matches.some(m => !m.selector.bottom);
  const bottom = matches.some(m => m.selector.bottom);
  let first = '', last = '', size = 0;
  return {
    matches,
    write(text) {
      size += text.length;
      if (top && first.length < limit) first += text.slice(0, limit - first.length);
      if (bottom) {
        last += text;
        // Amortize copying the tail on long streams of tiny writes.
        if (last.length > 2 * limit) last = last.slice(-limit);
      }
    },
    lines(fromBottom) {
      const rows = (fromBottom ? last.slice(-limit) : first).split(/\r?\n/);
      if (size > limit) {
        if (fromBottom) rows.shift();
        else rows.pop();
      }
      if (rows.at(-1) === '') rows.pop();
      return rows;
    },
  };
}

function selectorsFor(extensions) {
  const selectors = new Map();
  for (const { contributes, identifier, enabledApiProposals } of extensions) {
    if (!enabledApiProposals?.includes('terminalQuickFixProvider') || !Array.isArray(contributes?.terminalQuickFixes)) continue;
    for (const entry of contributes.terminalQuickFixes) {
      const { id, commandLineMatcher, outputMatcher, commandExitResult, kind } = entry ?? {};
      const { lineMatcher, anchor, offset = 0, length } = outputMatcher ?? {};
      if (typeof id !== 'string' || !id || selectors.has(id)
        || typeof commandLineMatcher !== 'string' || typeof lineMatcher !== 'string'
        || !['top', 'bottom'].includes(anchor) || !['success', 'error'].includes(commandExitResult)
        || !Number.isSafeInteger(offset) || offset < 0 || !Number.isSafeInteger(length) || length <= 0) continue;
      try {
        selectors.set(id, { id, owner: identifier.value.toLowerCase(), command: new RegExp(commandLineMatcher),
          matcher: new RegExp(lineMatcher), bottom: anchor === 'bottom', offset, length: Math.min(40, length),
          success: commandExitResult === 'success', explain: kind === 'explain' });
      } catch { /* An invalid pattern only disables this contribution. */ }
    }
  }
  return selectors;
}

// JSON arrays lose the extra fields of a RegExpMatchArray in the RPC codec.
const pack = match => ({ captures: [...match], index: match.index, groups: match.groups });

function match(selector, command, outputLines) {
  const { offset, length, bottom, matcher } = selector;
  const end = bottom ? outputLines.length - offset : Math.min(offset + length, outputLines.length);
  const start = bottom ? Math.max(0, end - length) : offset;
  if (start >= end) return;
  const lines = outputLines.slice(start, end).map(row => stripVTControlCharacters(row).split('\r').at(-1).trimEnd());
  const result = lines.join('\n').match(matcher);
  if (result) return { commandLine: command.input, commandLineMatch: pack(command), outputMatch: { regexMatch: pack(result), outputLines: lines } };
}

const plain = text => typeof text === 'string' && text.trim() && text.length <= 4096
  && !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(text);

function action(fix) {
  if (plain(fix?.terminalCommand)) {
    const run = fix.shouldExecute === true;
    return { label: (run ? 'Run: ' : 'Insert: ') + fix.terminalCommand, run, text: fix.terminalCommand };
  }
  if (fix?.uri?.scheme === 'https') {
    const uri = URI.revive(fix.uri);
    const target = URL.parse(uri.toString());
    if (uri.authority && target?.protocol === 'https:' && !target.username && !target.password) {
      return { label: say`Open: ${uri.toString()}`, uri };
    }
  }
  if (plain(fix?.id) && plain(fix.title)) return { label: fix.title, command: fix };
}

// Providers, pickers and the native pane must still refer to the same
// completed command when an asynchronous result arrives.
export function createTerminalFixes({ api, extensions, activate, execute, request, dispatch, emit, active, log }) {
  const selectors = selectorsFor(extensions);
  const providers = new Set();
  const pending = new Map();
  let sequence = 0;

  function dismiss(term) {
    const state = pending.get(term);
    if (!state?.picker) return;
    state.picker.dispose(true);
    state.picker = undefined;
  }

  function publish(term, state) {
    const choices = [];
    const seen = new Set();
    for (const job of state.jobs.values()) {
      for (const fix of job.fixes) {
        if (!fix.command && seen.has(fix.label)) continue;
        seen.add(fix.label);
        choices.push({ ...fix, job });
      }
    }
    if (!choices.length && !state.session) return;
    dismiss(term);
    state.choices = choices;
    state.session = choices.length ? ++sequence : null;
    emit(term, 'quickFixes', { session: state.session });
  }

  function release(job) {
    job.source.dispose(true);
    if (job.called) dispatch(api.$releaseTerminalQuickFixes(job.handle));
  }

  function clear(term) {
    const state = pending.get(term);
    if (!state) return;
    dismiss(term);
    pending.delete(term);
    for (const job of state.jobs.values()) release(job);
    if (state.session && !term.closed) emit(term, 'quickFixes', { session: null });
  }

  async function provide(term, state, job, result) {
    const { id, owner } = job.selector;
    try {
      await activate('onTerminalQuickFixRequest:' + id);
      if (job.source.token.isCancellationRequested || !providers.has(id)) return;
      job.called = true;
      const raw = await api.$provideTerminalQuickFixes(id, result, job.handle, job.source.token);
      if (job.source.token.isCancellationRequested) return;
      job.fixes = (Array.isArray(raw) ? raw.slice(0, 64) : [raw]).map(action).filter(Boolean);
      if (job.fixes.length) publish(term, state);
    } catch (error) {
      if (!job.source.token.isCancellationRequested) log('Terminal quick fixes from ' + owner + ': ' + error.message);
    }
  }

  function finished(term, code, output) {
    clear(term);
    if (!output || term.closed || !Number.isInteger(code)) return;
    const state = { jobs: new Map() };
    let top, bottom;
    for (const { selector, command } of output.matches) {
      if (selector.success !== (code === 0)) continue;
      const lines = selector.bottom ? bottom ??= output.lines(true) : top ??= output.lines(false);
      const result = match(selector, command, lines);
      if (!result) continue;
      const job = { selector, source: new CancellationTokenSource(), handle: ++sequence, fixes: [] };
      state.jobs.set(selector.id, job);
      pending.set(term, state);
      dispatch(provide(term, state, job, result));
    }
  }

  async function show(term, session) {
    const state = pending.get(term);
    if (!state?.session || state.picker || session !== state.session || !active(term)) return;
    const picker = state.picker = new CancellationTokenSource();
    const current = () => active(term) && pending.get(term)?.session === session && !picker.token.isCancellationRequested;
    try {
      const items = state.choices.map(({ label, job: { selector } }, handle) =>
        ({ handle, label, description: (selector.explain ? 'Explain · ' : '') + selector.owner }));
      const reply = await request({ type: 'pick', title: 'Terminal Quick Fixes', items }, picker.token);
      if (!current() || !reply.ok || !Number.isSafeInteger(reply.value)) return;
      const choice = state.choices[reply.value];
      if (!choice) return;
      const { text, run, uri, command, job } = choice;
      if (command) {
        return execute(command.id, command.arguments ?? [], current);
      } else if (uri) {
        return execute('vscode.open', [uri], current);
      } else {
        if (run) {
          const confirm = await request({ type: 'modalMessage', level: 'warn',
            text: 'Run this command from ' + job.selector.owner + ' in the terminal?',
            detail: text, buttons: [{ label: say('Run'), handle: 1, isCloseAffordance: false }] }, picker.token);
          if (!current() || !confirm.ok || confirm.value !== 1) return;
        }
        emit(term, 'quickFixInput', { session, text, run });
        clear(term);
      }
    } finally {
      if (state.picker === picker) {
        state.picker = undefined;
        picker.dispose();
      }
    }
  }

  return {
    capture: selectors.size ? line => outputBuffer(selectors, line) : undefined,
    clear, finished, show, dismiss,
    showActive(term) { return show(term, pending.get(term)?.session); },
    service: {
      $registerQuickFixProvider(id, extensionId) {
        if (selectors.get(id)?.owner === extensionId.toLowerCase()) providers.add(id);
      },
      $unregisterQuickFixProvider(id) {
        if (!providers.delete(id)) return;
        for (const [term, state] of pending) {
          const job = state.jobs.get(id);
          if (!job) continue;
          state.jobs.delete(id);
          release(job);
          publish(term, state);
          if (!state.jobs.size) pending.delete(term);
        }
      },
    },
  };
}
