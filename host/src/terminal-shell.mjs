import { randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { isAbsolute, join } from 'node:path';
import { setImmediate as immediate } from 'node:timers/promises';
import { StringDecoder } from 'node:string_decoder';
import { TerminalShellExecutionCommandLineConfidence as Confidence } from 'vs/workbench/api/common/extHostTypes.js';
import bash from 'vs/workbench/contrib/terminal/common/scripts/shellIntegration-bash.sh';
import zshenv from 'vs/workbench/contrib/terminal/common/scripts/shellIntegration-env.zsh';
import zprofile from 'vs/workbench/contrib/terminal/common/scripts/shellIntegration-profile.zsh';
import zshrc from 'vs/workbench/contrib/terminal/common/scripts/shellIntegration-rc.zsh';
import zlogin from 'vs/workbench/contrib/terminal/common/scripts/shellIntegration-login.zsh';

// Inject the pinned Code - OSS startup scripts only into interactive system
// shells. Never change arbitrary executables, -c scripts or strict environments.
export function shellIntegration(term, config, env, api, input, fixes) {
  if (term.custom || config.strictEnv || process.platform === 'win32') return;
  const shell = config.shellPath || process.env.SHELL;
  if (!/^\/(?:usr\/)?bin\/(?:bash|zsh)$/.test(shell)) return;
  const flags = config.shellArgs ?? [];
  if (!Array.isArray(flags) || flags.some(flag => !['-i', '-l', '-il', '-li', '--login'].includes(flag))) return;
  const login = flags.some(flag => flag.includes('l'));
  const dir = mkdtempSync(join(tmpdir(), 'code-gpui-shell-'));
  const dispose = () => rmSync(dir, { recursive: true, force: true });
  try {
    const nonce = randomUUID();
    const vars = {
      VSCODE_INJECTION: '1', VSCODE_NONCE: nonce, VSCODE_STABLE: '1',
      VSCODE_SHELL_INTEGRATION: null, VSCODE_SHELL_ENV_REPORTING: null,
      VSCODE_ENV_REPLACE: null, VSCODE_ENV_PREPEND: null, VSCODE_ENV_APPEND: null,
      VSCODE_SHELL_LOGIN: login ? '1' : null,
    };
    const args = ['-i'];
    if (shell.endsWith('/bash')) {
      const file = join(dir, 'bashrc');
      writeFileSync(file, bash, { mode: 0o600 });
      args.unshift('--init-file', file);
    } else {
      for (const [name, script] of Object.entries({ zshenv, zprofile, zshrc, zlogin })) {
        writeFileSync(join(dir, '.' + name), script, { mode: 0o600 });
      }
      if (login) args.unshift('-l');
      vars.USER_ZDOTDIR = env.ZDOTDIR || process.env.ZDOTDIR || env.HOME || homedir();
      vars.ZDOTDIR = dir;
    }
    return { launch: { shell, args, env: vars }, ...monitor(term, nonce, api, input, dispose, fixes) };
  } catch (error) {
    dispose();
    throw error;
  }
}

const prefix = '\x1b]633;';
// On macOS Bash 3.2, printf %02x sign-extends non-ASCII bytes.
// Decode byte runs together and leave escaped literal backslashes intact.
const decode = value => value.replace(/\\\\|(?:\\x(?:f{14})?[\da-f]{2})+/gi,
  part => part === '\\\\' ? '\\' : Buffer.from(part.replace(/\\x(?:f{14})?/gi, ''), 'hex').toString());

// Preserve split UTF-8 and OSC sequences without buffering the output of a
// whole command. Ignore unfinished control strings beyond a bounded prefix.
function scanner(osc, output) {
  const decoder = new StringDecoder();
  let pending = '';
  return data => {
    pending += data ? decoder.write(data) : decoder.end();
    while (pending) {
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
      if (end < 0 && data && pending.length <= 65536) return;
      if (end < 0 || pending[end + prefix.length] !== '\x07') {
        output(prefix);
        pending = pending.slice(prefix.length);
        continue;
      }
      osc(pending.slice(prefix.length, end + prefix.length));
      pending = pending.slice(end + prefix.length + 1);
    }
  };
}

function monitor(term, nonce, api, input, dispose, fixes) {
  const { id } = term;
  const queue = [];
  let cwd, requested, running, command, status, closed = false;
  function next() {
    if (!closed && cwd && !running && requested == null && queue.length) {
      requested = queue.shift();
      input(term, requested.replace(/\r?\n/g, '\r') + '\r');
    }
  }
  function end(code) {
    if (!running) return;
    const { line, trusted, capture } = running;
    if (!closed) fixes.finished(term, code, capture);
    running = undefined;
    events.push(['$shellExecutionEnd', line, Confidence.High, trusted, code]);
  }
  const events = [];
  async function flush() {
    for (const [method, ...args] of events.splice(0)) {
      await api[method](id, ...args);
      // The upstream API resolves $shellExecutionEnd before its data
      // iterators finish. Let those settle before the next start or close.
      if (method === '$shellExecutionEnd') await immediate();
    }
  }
  function output(text) {
    if (!text) return;
    status = command = undefined;
    if (running) {
      running.capture?.write(text);
      events.push(['$shellExecutionData', text]);
    }
  }
  const scan = scanner(value => {
    // Only accept the E+C and D+Cwd pairs emitted by this shell. OSC strings
    // from process output cannot request execution or select another terminal.
    const signed = value.endsWith(';' + nonce);
    if (signed && value.startsWith('P;Cwd=')) {
      const path = decode(value.slice(6, -nonce.length - 1));
      if (!isAbsolute(path)) return;
      if (!cwd) events.push(['$shellIntegrationChange', true]);
      if (cwd !== path) events.push(['$cwdChange', path]);
      cwd = path;
      end(status);
      status = command = undefined;
    } else if (signed && value.startsWith('E;')) {
      command = decode(value.slice(2, -nonce.length - 1));
    } else if (value === 'C' && command && cwd && !running) {
      const line = command;
      const trusted = requested === line;
      requested = command = undefined;
      fixes.clear(term);
      running = { line, trusted, capture: fixes.capture?.(line) };
      events.push(['$shellExecutionStart', true, line, Confidence.High, trusted, cwd]);
    } else if (/^D;\d{1,3}$/.test(value) && running) {
      // A D marker alone is unauthenticated. Wait for the signed cwd update.
      status = Number(value.slice(2));
    } else {
      command = status = undefined;
    }
  }, output);

  return {
    inputChanged() {
      if (running) running.capture = undefined;
      fixes.clear(term);
    },
    execute(line) {
      if (closed || !cwd || typeof line !== 'string') return;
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
      try {
        scan();
        end(code);
        await flush();
        if (cwd) await api.$closeTerminal(id);
      } finally { dispose(); }
    },
  };
}
