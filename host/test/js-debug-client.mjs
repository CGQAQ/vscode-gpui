// What the tests of the debugger share: a folder with files, and an editor that
// talks to the debugger.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { Debug } from '../extensions/javascript-debug/adapter.mjs';

const ends = new WeakMap();

/** Something for the end of a test. What came last is done first, since it can use the rest. */
export function atEnd(t, run) {
  let list = ends.get(t);
  if (!list) {
    ends.set(t, list = []);
    t.after(async () => { for (const run of list.reverse()) await run(); });
  }
  list.push(run);
}

/** A folder with these files. */
export function files(t, texts) {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'gpui-js-debug-')));
  atEnd(t, () => rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 50 }));
  for (const [name, text] of Object.entries(texts)) {
    mkdirSync(dirname(join(dir, name)), { recursive: true });
    writeFileSync(join(dir, name), text);
  }
  return { dir, at: name => join(dir, name) };
}

export class Client {
  events = []; output = ''; asked = []; #seq = 0; #waiting = new Map(); #at = new Map(); #look = new Set();

  constructor(t, host) {
    this.debug = new Debug(message => {
      if (message.type === 'response') return this.#waiting.get(message.request_seq)(message);
      if (message.type === 'request') return this.onRequest(message);
      this.events.push(message);
      if (message.event === 'output') this.output += message.body.output;
      for (const look of [...this.#look]) look();
    }, host);
    atEnd(t, () => this.debug.config && this.send('disconnect', { terminateDebuggee: true }).catch(() => {}));
  }

  send(command, args) {
    return new Promise((resolve, reject) => {
      const seq = ++this.#seq;
      this.#waiting.set(seq, ({ success, body, message }) => success ? resolve(body) : reject(new Error(message)));
      void this.debug.receive({ seq, type: 'request', command, arguments: args });
    });
  }

  until(find) {
    return new Promise((resolve, reject) => {
      const look = () => {
        const found = find();
        if (found === undefined) return;
        this.#look.delete(look);
        clearTimeout(limit);
        resolve(found);
      };
      const limit = setTimeout(() => reject(new Error('Waited in vain. Output: ' + this.output)), 20000);
      this.#look.add(look);
      look();
    });
  }

  /** The next event of a kind. */
  next(name) {
    return this.until(() => {
      const from = this.#at.get(name) ?? 0, i = this.events.findIndex((event, i) => i >= from && event.event === name);
      if (i < 0) return;
      this.#at.set(name, i + 1);
      return this.events[i].body ?? {};
    });
  }

  says(text) { return this.until(() => this.output.includes(text) || undefined); }

  async start(config, { breakpoints = {}, filters = [], filterOptions } = {}) {
    await this.send('initialize', {});
    const begun = this.send(config.request, { type: 'node', skipFiles: ['<node_internals>/**'], ...config });
    begun.catch(() => {});
    await this.next('initialized');
    for (const [path, rows] of Object.entries(breakpoints)) await this.breakpoints(path, rows);
    await this.send('setExceptionBreakpoints', { filters, filterOptions });
    await this.send('configurationDone');
    await begun;
  }

  async breakpoints(path, rows) {
    const all = rows.map(row => typeof row === 'number' ? { line: row } : row);
    return (await this.send('setBreakpoints', { source: { path }, breakpoints: all })).breakpoints;
  }

  /** The next stop, with its frames. */
  async stop() {
    const event = await this.next('stopped');
    const { stackFrames } = await this.send('stackTrace', { threadId: event.threadId });
    const [top] = stackFrames;
    return { ...event, frames: stackFrames, top, frameId: top.id, place: `${top.name} ${top.source?.name}:${top.line}` };
  }

  async go(command, stop) {
    await this.send(command, { threadId: stop.threadId });
    return this.stop();
  }

  async value(expression, frameId, context = 'watch') { return (await this.send('evaluate', { expression, frameId, context })).result; }

  async inside(variablesReference, more) {
    const { variables } = await this.send('variables', { variablesReference, ...more });
    return Object.fromEntries(variables.map(({ name, value }) => [name, value]));
  }
}
