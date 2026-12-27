// The process between the app and another computer, as the app uses it.
import { spawn } from 'node:child_process';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createInput } from '../src/remote/input.mjs';

const program = resolve(import.meta.dirname, '../dist/link.mjs');

/** The app's side of the connection. `address` answers like the resolver of an extension. */
export async function link(address, authority = 'test+plain') {
  const child = spawn(process.execPath, [program], { stdio: ['pipe', 'pipe', 'inherit'] });
  const states = [], facts = [], logs = [], news = [], orders = [], waiting = new Map(), changed = [], terminals = new Map();
  const send = (message, content) => {
    child.stdin.write(JSON.stringify({ ...message, bytes: content?.length }) + '\n');
    if (content) child.stdin.write(content);
  };
  /** What the app hears of a terminal with this number. */
  function terminal(number) {
    if (!terminals.has(number)) {
      const end = Promise.withResolvers();
      terminals.set(number, { text: '', chars: 0, ended: end.promise, end: end.resolve, waits: [],
        async until(text) { while (!this.text.includes(text)) await new Promise(done => this.waits.push(done)); } });
    }
    return terminals.get(number);
  }
  const reading = (async () => {
    const next = createInput(child.stdout);
    for (let message; (message = await next());) {
      const { type, id, attempt, state, value, error, content } = message;
      if (type === 'address') Promise.resolve(address(attempt)).then(place => send({ type, attempt, ...place }));
      else if (type === 'log') logs.push(message.text);
      else if (type === 'changed') news.push(...message.changes);
      else if (type === 'terminal') {
        const one = terminal(message.terminal);
        if (content) one.text += content;
        one.chars += message.chars ?? 0;
        one.pid ??= message.pid;
        if ('code' in message) one.end(message.code);
        one.waits.splice(0).forEach(done => done());
      }
      else if (type === 'unwatched') news.push(message.text);
      else if (type === 'code') { orders.push(message); changed.splice(0).forEach(f => f()); }
      else if (type === 'state') { facts.push(message); states.push(state === 'failed' ? message.text : state); changed.splice(0).forEach(f => f()); }
      else if (error) waiting.get(id)?.reject(Object.assign(new Error(error.text), { code: error.code }));
      else waiting.get(id)?.resolve(content === undefined ? value : { ...value, text: content.toString() });
    }
  })();
  let last = 0, ended;
  send({ type: 'start', authority });
  return {
    states, facts, logs, news, orders, child, send, terminal,
    ask(type, path, more, content) {
      const answer = Promise.withResolvers();
      waiting.set(++last, answer);
      send({ type, id: last, path: path.startsWith('/') ? path : pathToFileURL(path).pathname, ...more }, content);
      return answer.promise;
    },
    /** Wait until a state has come so many times. */
    async until(state, times = 1) {
      while (states.filter(it => it === state).length < times) await new Promise(done => changed.push(done));
    },
    /** What `code` in a terminal wants next. */
    async order() {
      while (!orders.length) await new Promise(done => changed.push(done));
      return orders.shift();
    },
    /** Watch these folders and files. Nobody hears an answer. */
    watch: wanted => send({ type: 'watch', id: 0, wanted }),
    now: () => send({ type: 'now' }),
    /** The process stops without a word. */
    crash() {
      ended = new Promise(done => child.once('exit', done));
      child.kill();
      return ended;
    },
    end: () => ended ??= (async () => {
      const exit = new Promise(done => child.once('exit', done));
      child.stdin.end();
      await reading;
      return exit;
    })(),
  };
}
