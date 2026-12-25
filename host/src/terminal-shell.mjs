// What the scripts of the shell integration report: folders, commands, how they
// ended, and some variables. The workbench loads the scripts, also in the
// shells that someone opens, and passes on what they write.
import { release } from 'node:os';
import { isAbsolute, win32 } from 'node:path';
import { setImmediate as immediate } from 'node:timers/promises';
import { StringDecoder } from 'node:string_decoder';
import { isDeepStrictEqual, stripVTControlCharacters } from 'node:util';
import { TerminalShellExecutionCommandLineConfidence as Confidence } from 'vs/workbench/api/common/extHostTypes.js';

// The console of Windows 10 can tear long reports, so PowerShell doesn't sign
// them there.
const torn = process.platform === 'win32' && Number(release().split('.')[2]) < 22000;

const prefix = '\x1b]633;';
// On macOS Bash 3.2, printf %02x sign-extends non-ASCII bytes.
// Decode byte runs together and leave escaped literal backslashes intact.
const decode = value => value.replace(/\\\\|(?:\\x(?:f{14})?[\da-f]{2})+/gi,
  part => part === '\\\\' ? '\\' : Buffer.from(part.replace(/\\x(?:f{14})?/gi, ''), 'hex').toString());

// Preserve split UTF-8 and OSC sequences without buffering the output of a
// whole command. Ignore unfinished control strings beyond a bounded prefix.
function scanner(osc, output) {
  const decoder = new StringDecoder();
  let pending = '', discarding = false;
  return data => {
    pending += data ? decoder.write(data) : decoder.end();
    while (pending) {
      // An oversized frame can still carry a signature in a later chunk.
      // Discard through the terminator without retaining or forwarding it.
      if (discarding) {
        const stop = pending.search(/[\x07\x1b]/);
        if (stop < 0) { pending = ''; return; }
        discarding = false;
        pending = pending.slice(stop + Number(pending[stop] === '\x07'));
        continue;
      }
      const start = pending.indexOf(prefix);
      if (start < 0) {
        const tail = pending.lastIndexOf('\x1b');
        const keep = data && tail >= 0 && prefix.startsWith(pending.slice(tail)) ? tail : pending.length;
        output(pending.slice(0, keep));
        pending = pending.slice(keep);
        return;
      }
      output(pending.slice(0, start));
      pending = pending.slice(start);
      const end = pending.slice(prefix.length).search(/[\x07\x1b]/);
      const last = end + prefix.length;
      // A frame can also end with an escape and a backslash.
      if (end < 0 || data && pending.length === last + 1 && pending[last] === '\x1b') {
        if (pending.length > 65536) { discarding = true; pending = ''; }
        return;
      }
      const long = pending.startsWith('\x1b\\', last);
      if (pending[last] !== '\x07' && !long) {
        pending = pending.slice(last);
        continue;
      }
      if (last <= 65536) osc(pending.slice(prefix.length, last));
      pending = pending.slice(last + (long ? 2 : 1));
    }
  };
}

// The proposed command event expects plain text, unlike the streaming shell
// execution API. Omit output rather than keeping an unbounded command buffer.
const maxOutput = 128 * 1024;
function plainOutput(text) {
  if (!text) return;
  return stripVTControlCharacters(text).replaceAll('\r\n', '\n')
    .split('\n').map(line => line.split('\r').at(-1).trimEnd()).join('\n') || undefined;
}

/**
 * Follows the reports in what a shell writes. The scripts sign theirs with a
 * secret, so that a program in the terminal can't write any in their name. A
 * shell without the scripts can still load some by itself. Its reports count
 * too, but nothing in them is trusted.
 */
export function shellReports(term, { api, run, known, settle, fixes, listeners, far = false }) {
  const { id } = term;
  const queue = [];
  const events = [];
  let data = '';
  let secret, shell;
  let found, cwd, requested, running, command, ended, closed;
  let variables, coming;

  function next() {
    if (closed || !found || running || requested != null || !queue.length) return;
    requested = queue.shift();
    run(requested);
  }

  function recognize() {
    if (found) return;
    found = true;
    events.push(['$shellIntegrationChange', true]);
    if (!cwd) events.push(['$cwdChange', undefined]);
    tellVariables();
    known();
  }

  function tellVariables() {
    if (found && variables) events.push(['$shellEnvChange', [...variables.keys()], [...variables.values()], true]);
  }

  // They come at every prompt, all at once or one by one.
  function hearVariables(report) {
    const [kind, name, value = ''] = report.split(';');
    if (kind === 'EnvSingleStart') coming = new Map(name === '1' ? [] : variables);
    else if (kind === 'EnvSingleEntry') coming?.set(name, decode(value));
    else if (kind === 'EnvSingleDelete') coming?.delete(name);
    else {
      let all = coming;
      coming = undefined;
      if (kind === 'EnvJson') {
        try { all = new Map(Object.entries(JSON.parse(decode(name))).filter(([, text]) => typeof text === 'string')); }
        catch { return; }
      }
      if (!all || isDeepStrictEqual(all, variables)) return;
      variables = all;
      tellVariables();
    }
  }

  function end(code) {
    ended = undefined;
    if (!running) return;
    const { line, trusted, capture } = running;
    if (!closed) fixes.finished(term, code, capture);
    events.push(['$shellExecutionEnd', line, Confidence.High, trusted, code]);
    // A command that exits the shell only triggers the normal shell execution
    // end event. The proposed event requires the next prompt.
    if (!closed && listeners.command) {
      events.push([listeners.command, { commandLine: line, cwd: running.cwd,
        exitCode: code, output: plainOutput(running.output) }]);
    }
    running = undefined;
    settle();
  }

  async function flush() {
    const batch = events.splice(0);
    if (data) {
      const text = data;
      data = '';
      await listeners.data?.(id, text);
    }
    for (const [method, ...args] of batch) {
      if (typeof method === 'function') {
        if (method === listeners.command) await method(id, ...args);
        continue;
      }
      await api[method](id, ...args);
      // The upstream API resolves $shellExecutionEnd before its data
      // iterators finish. Let those settle before the next start or close.
      if (method === '$shellExecutionEnd') await immediate();
    }
  }

  function output(text) {
    if (!text) return;
    if (listeners.data) data += text;
    if (!running) return;
    running.capture?.write(text);
    if (running.output !== undefined) {
      running.output = running.output.length + text.length <= maxOutput ? running.output + text : undefined;
    }
    events.push(['$shellExecutionData', text]);
  }

  const scan = scanner(whole => {
    // Some scripts end the report with one more sign after the secret.
    if (/^EnvSingle(?:Start|End);.*;$/.test(whole)) whole = whole.slice(0, -1);
    const signed = !!secret && whole.endsWith(';' + secret);
    const value = signed ? whole.slice(0, -secret.length - 1) : whole;
    // The raw listener gets VT sequences, never the shell's authentication
    // token. Reassemble split OSC frames before removing the signature.
    if (listeners.data) data += prefix + value + '\x07';
    // The marks of prompts have no signature. Alone they decide nothing in a
    // shell that signs the rest.
    const loose = !secret || torn && shell === 'pwsh';
    const counts = signed || loose;
    if (signed && /^Env(?:Json|Single(?:Start|Entry|Delete|End))(?:;|$)/.test(value)) {
      hearVariables(value);
    } else if (counts && value.startsWith('P;Cwd=')) {
      const path = decode(value.slice(6));
      // The other computer can have another system.
      if (!(far ? win32.isAbsolute(path) : isAbsolute(path))) return;
      const moved = cwd !== path;
      cwd = path;
      recognize();
      if (moved) events.push(['$cwdChange', path]);
      end(ended?.code);
    } else if (counts && value.startsWith('E;')) {
      command = { line: decode(value.slice(2).split(';')[0]), trusted: signed };
    } else if (value === 'C' && command?.line && !running) {
      const { line, trusted } = command;
      requested = command = ended = undefined;
      recognize();
      fixes.clear(term);
      running = { line, trusted, cwd, output: listeners.command ? '' : undefined, capture: fixes.capture?.(line) };
      settle();
      events.push(['$shellExecutionStart', true, line, Confidence.High, trusted, cwd]);
    } else if (/^D(?:;-?\d{1,10})?$/.test(value) && running) {
      // It is only a claim until the shell signs the folder of its next prompt.
      ended = { code: value.length > 1 ? Number(value.slice(2)) : undefined };
      if (loose) end(ended.code);
    } else if (value === 'A' && loose) {
      recognize();
    } else if (value === 'B' && ended && shell === 'pwsh') {
      // PowerShell can be in places that are no folders, such as the registry.
      end(ended.code);
    }
  }, output);

  return {
    /**
     * The shell runs. Without a secret it has no scripts. The workbench may
     * have heard variables before this host was there.
     */
    begin(name, own, heard) {
      [shell, secret] = [name, own];
      if (heard) variables = new Map(Object.entries(heard));
    },
    known: () => !closed && !!found,
    atPrompt: () => !closed && !!found && !running,
    folder: () => cwd,
    // Fixes look at the output of some commands.
    needsOutput: () => !!running?.capture,
    /** The shell starts again, so a command that still ran will not end. */
    drop() { closed = true; },
    discardCommandOutput() {
      if (running) running.output = undefined;
    },
    inputChanged() {
      if (running) running.capture = undefined;
      fixes.clear(term);
      settle();
    },
    execute(line) {
      if (closed || !found || typeof line !== 'string') return;
      queue.push(line);
      next();
    },
    async write(bytes) {
      if (closed) return;
      scan(bytes);
      await flush();
      next();
    },
    async close(code) {
      if (closed) return;
      closed = true;
      fixes.clear(term);
      scan();
      end(code);
      await flush();
      if (found) await api.$closeTerminal(id);
    },
  };
}
