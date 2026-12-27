// Runs at the start of every Node program that is debugged, before its own
// code. It turns on the inspector, tells the debugger its address, and waits
// until the debugger has set all breakpoints. NODE_OPTIONS names this file, so programs that
// the program starts do the same.
'use strict';

const NAME = 'CODE_GPUI_JAVASCRIPT_DEBUG';

// Those that install packages or start scripts only have code of others.
const TOOLS = /[\\/](node_modules[\\/](npm|corepack|yarn|pnpm|node-gyp)[\\/]|npm-cli\.js$|npx-cli\.js$|yarn(-\d[^\\/]*)?\.c?js$|pnpm\.c?js$)/;

function wanted({ filter, tools }, script) {
  if (filter === 'onlyWithFlag') return false;
  if (!filter || filter === 'always') return true;
  // Smart Attach looks at the script. A tool that runs the code of the user counts too.
  if (!script) return true;
  const path = script.replace(/\\/g, '/'), tool = /\/node_modules\/(?:\.bin\/)?(?:@[^/]+\/)?([^/]+)/.exec(path);
  if (tool && tools.known.includes(tool[1].replace(/\.\w+$/, ''))) return true;
  return tools.patterns.reduce((fits, [not, source]) => new RegExp(source, 'i').test(path) ? !not : fits, false);
}

/**
 * Sends the text from a thread of its own, and stands still until the answer.
 * The inspector goes on with its work meanwhile. If the debugger ends, so does
 * the waiting.
 */
function ask(address, text) {
  const { Worker } = require('worker_threads');
  const done = new Int32Array(new SharedArrayBuffer(4));
  const worker = new Worker(`
    const { workerData: { address, text, done } } = require('worker_threads');
    const end = () => { Atomics.store(done, 0, 1); Atomics.notify(done, 0); socket.destroy(); };
    const socket = require('net').connect(address, () => socket.write(text + '\\0'));
    socket.on('data', () => end()).on('error', end).on('close', end);
  `, { eval: true, name: 'code-gpui-debug', env: {}, execArgv: [], workerData: { address, text, done } });
  worker.on('error', () => {});
  worker.unref();
  Atomics.wait(done, 0, 0);
}

/** A file with a source map is about to run. `map` is where the map is, if a tool has just made the code. */
function loads(file, map) {
  return [file, map]; // The debugger stops here and sets the breakpoints of the file.
}

/**
 * Tells of files with source maps. The inspector tells of them too, but the
 * code runs on meanwhile. A getter is done before the code of the file starts,
 * so it is in no stack. Only what a tool makes in memory needs a function
 * around it.
 */
function watch() {
  const Module = require('module'), fs = require('fs');
  const own = Object.getOwnPropertyDescriptor(Module.prototype, '_compile');
  if (!own?.value) return;
  let compile = own.value;
  const usual = { ...Module._extensions }, mapped = /\/\/[#@]\s*sourceMappingURL=(\S+)\s*$/;
  /** The same function, but the debugger learns of the code first. */
  const told = inner => Object.assign(function _compile(code, file, ...rest) {
    const [, map] = typeof code === 'string' && mapped.exec(code.slice(code.lastIndexOf('\n//') + 1)) || [];
    if (map) loads(file, map);
    return Reflect.apply(inner, this, [code, file, ...rest]);
  }, inner);
  Object.defineProperty(Module.prototype, '_compile', {
    configurable: true, enumerable: own.enumerable,
    get() {
      const { filename } = this ?? {};
      if (typeof filename !== 'string' || /[\\/]node_modules[\\/]/.test(filename)) return compile;
      const kind = /\.\w+$/.exec(filename)?.[0] ?? '.js';
      if (Module._extensions[kind] !== usual[kind]) return told(compile);
      try {
        if (fs.readFileSync(filename, 'latin1').includes('sourceMappingURL=')) loads(filename);
      } catch { /* Nobody has written it to a disk. */ }
      return compile;
    },
    set(value) {
      // Some tools give one module a function of its own.
      if (this === Module.prototype) compile = value;
      else Object.defineProperty(this, '_compile', { value, configurable: true, enumerable: true, writable: true });
    },
  });
}

/** Ends the part of NODE_OPTIONS that brought this file. */
function leave(options) {
  delete process.env[NAME];
  const own = process.env.NODE_OPTIONS;
  if (!own) return;
  const rest = own.replace(options, '').trim();
  if (rest) process.env.NODE_OPTIONS = rest;
  else delete process.env.NODE_OPTIONS;
}

function start() {
  const { isMainThread } = require('worker_threads');
  const told = process.env[NAME];
  if (!told) return;
  const settings = JSON.parse(told);
  if (!isMainThread) return watch();
  const script = process.argv[1] && require('path').resolve(process.argv[1]);
  if (process.env.ELECTRON_RUN_AS_NODE && process.env.VSCODE_ESM_ENTRYPOINT) return;
  const inspector = require('inspector');
  let url = inspector.url();
  if (TOOLS.test(script ?? '')) {
    // The debugger only learns that it is still there.
    if (settings.follow) {
      const socket = require('net').connect(settings.address, () => socket.write(JSON.stringify({ pid: process.pid, passes: true }) + '\0'));
      socket.on('error', () => {}).on('data', () => {}).unref();
    }
    return;
  }
  if (!url && !wanted(settings, script)) return;
  if (settings.once) leave(settings.options);
  if (!url) {
    inspector.open(0, '127.0.0.1');
    url = inspector.url();
  }
  if (!url) return;
  const text = JSON.stringify({ url, pid: process.pid, ppid: process.ppid, script, cwd: process.cwd() });
  ask(settings.address, text);
  watch();
}

// A program must run even if none of this works. The debugger can also load
// this file into one that runs already.
if (module.parent?.id === 'internal/preload') {
  try { start(); } catch { /* It runs without the debugger. */ }
}

module.exports = { watch };
