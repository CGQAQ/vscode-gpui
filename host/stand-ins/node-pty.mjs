// Terminals of the test server. Their programs only get pipes, which is
// enough for one that reads lines. What people type comes back as it does
// from a real terminal, unless the program wants each key and shows it itself.
import { spawn as start } from 'node:child_process';
import { basename } from 'node:path';

const listeners = () => {
  const all = new Set();
  return { fire: value => all.forEach(f => f(value)), on: f => (all.add(f), { dispose: () => all.delete(f) }) };
};

export function spawn(file, args, { cwd, env, cols, rows }) {
  const raw = typeof args === 'string';
  const child = start(file, raw ? [args] : args, { cwd, env: { ...env, TERMINAL_SIZE: `${cols}x${rows}` }, windowsHide: true, windowsVerbatimArguments: raw });
  const data = listeners(), exit = listeners(), outputs = [child.stdout, child.stderr];
  const show = text => data.fire(text.replace(/\r?\n/g, '\r\n'));
  for (const output of outputs) output.setEncoding('utf8').on('data', show);
  child.stdin.on('error', () => {});
  child.on('error', error => show(error.message + '\n')).on('close', (code, signal) => exit.fire({ exitCode: code ?? 1, signal }));
  return {
    get pid() { return child.pid; },
    process: basename(file),
    onData: data.on,
    onExit: exit.on,
    write(input) {
      const text = String(input);
      if (env.TELL_KEYS) return child.stdin.write(text);
      if (text.includes('\x03')) return child.kill();
      show(text.replaceAll('\r', '\n'));
      child.stdin.write(text.replaceAll('\r', '\n'));
    },
    // A program can't ask for the size, so it gets a line.
    resize(columns, lines) { if (env.TELL_SIZE) child.stdin.write(`size ${columns}x${lines}\n`); },
    clear() {},
    kill(signal) { child.kill(signal); },
    pause: () => outputs.forEach(output => output.pause()),
    resume: () => outputs.forEach(output => output.resume()),
  };
}
