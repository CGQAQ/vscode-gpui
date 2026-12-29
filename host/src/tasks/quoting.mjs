import nodePath from 'node:path';

// ShellQuoting of the extension API.
const Escape = 1, Strong = 2, Weak = 3;
const names = { escape: Escape, strong: Strong, weak: Weak };

const posix = { escape: { escapeChar: '\\', charsToEscape: ' "\'' }, strong: "'", weak: '"' };
const powershell = { escape: { escapeChar: '`', charsToEscape: ' "\'()' }, strong: "'", weak: '"' };
const shells = { cmd: { strong: '"' }, powershell, pwsh: powershell, bash: posix, zsh: posix, sh: posix, dash: posix, ksh: posix, fish: posix, wsl: posix };

const list = value => Array.isArray(value) && value.every(item => typeof item === 'string');
const text = value => typeof value === 'string' ? value : list(value) ? value.join(' ') : undefined;

/** A command or an argument of tasks.json: a text, several words, or either with its kind of quotes. */
export function word(value) {
  const plain = text(value);
  if (plain !== undefined) return plain;
  const inner = text(value?.value);
  return inner ? { value: inner, quoting: names[String(value.quoting).toLowerCase()] ?? Strong } : undefined;
}

export const shellName = (path, { parse } = nodePath) => parse(path).name.toLowerCase();

/** What a shell runs for a command and its arguments. A text without its own kind of quotes gets some only for a blank. */
export function commandLine(execution, substitute, shell, own, { paths, platform } = { platform: process.platform }) {
  const name = shellName(shell, paths);
  const marks = own ?? shells[name] ?? (platform === 'win32' ? powershell : posix);
  const isPowerShell = marks === powershell;

  function needsQuotes(value) {
    if (value.length > 1 && [marks.strong, marks.weak].includes(value[0]) && value.at(-1) === value[0]) return false;
    let quote;
    for (let i = 0; i < value.length; i++) {
      const c = value[i];
      if (c === quote) quote = undefined;
      else if (quote !== undefined) continue;
      else if (c === (marks.escape?.escapeChar ?? marks.escape)) i++;
      else if (c === marks.strong || c === marks.weak) quote = c;
      else if (c === ' ') return true;
    }
    return false;
  }

  // Quotes inside of quotes would end them.
  function strong(value, program) {
    if (marks === posix) return "'" + value.replaceAll("'", "'\\''") + "'";
    if (!isPowerShell) return marks.strong + value + marks.strong;
    if (program) {
      // Windows PowerShell drops double quotes on the way to a program, and
      // a backslash at the end would keep the quote behind it.
      value = value.replace(/(\\*)"/g, '$1$1\\"') || '""';
      if (/\s/.test(value)) value = value.replace(/\\+$/, '$&$&');
    }
    // It reads typographic apostrophes as quotes, too.
    return "'" + value.replace(/['\u2018-\u201b]/g, '$&$&') + "'";
  }

  function quote(value, kind, program) {
    if (kind === Strong && marks.strong) return [strong(value, program), true];
    if (kind === Weak && marks.weak) {
      return [marks.weak + (own ? value : value.replaceAll('"', isPowerShell ? '`"' : '\\"')) + marks.weak, true];
    }
    if (kind === Escape && marks.escape) {
      const { escapeChar = marks.escape, charsToEscape = ' ' } = marks.escape;
      return [[...value].map(c => charsToEscape.includes(c) ? escapeChar + c : c).join(''), true];
    }
    return [value, false];
  }

  const command = execution.commandLine ?? execution.command, args = execution.args ?? [];
  const resolve = input => substitute(typeof input === 'string' ? input : input?.value);
  const kind = input => typeof input === 'string' ? undefined : names[input.quoting] ?? input.quoting;
  const wrap = (value, how, program) => how === undefined && !needsQuotes(value) ? [value, false] : quote(value, how ?? Strong, program);
  const first = resolve(command);
  // A whole line keeps its blanks. Those of a variable belong to a path.
  if (!args.length && typeof command === 'string' && (first === command || needsQuotes(command))) return first;
  const [start, quoted] = wrap(first, kind(command));
  const legacy = name === 'powershell' && /\.(exe|com)$/i.test(first);
  const line = [start, ...args.map(arg => wrap(resolve(arg), kind(arg), legacy)[0])].join(' ');
  return isPowerShell && quoted ? '& ' + line : line;
}

/** The Command Prompt reads quotes in its own way, so a line with some has to come from a variable. */
export function promptLine(line, env) {
  const names = new Map(Object.keys(env).map(name => [name.toLowerCase(), name]));
  return line.replace(/%([^%:]+)%/g, (all, name) => env[names.get(name.toLowerCase())] ?? all);
}
