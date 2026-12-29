import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, mkdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';

// Code - OSS encodes a Windows drive's colon in URI.toString().
export function fileUri(path) {
  return pathToFileURL(path).href.replace(/^(file:\/\/\/[a-z]):/i, '$1%3A');
}

// URI.fsPath and the workbench's document keys spell a Windows drive in lower
// case. Labels, prompts and resolved variables spell it in upper case.
export const fsPath = path => path.replace(/^[A-Z]:/, drive => drive.toLowerCase());
export const displayPath = path => path.replace(/^[a-z]:/, drive => drive.toUpperCase());

export function project(t) {
  const dir = fsPath(realpathSync(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))));
  const hosts = [];
  t.after(async () => {
    await Promise.all(hosts.map(stop => stop()));
    // Windows keeps the folder of a program that has just ended for a moment.
    rmSync(dir, { force: true, recursive: true, maxRetries: 10, retryDelay: 50 });
  });
  const root = join(dir, 'project');
  mkdirSync(root);
  const path = join(root, 'test.js');
  writeFileSync(path, 'source');
  return { dir, root, path, hosts };
}

// Asks for suggestions and accepts one the way the native editor does. It keeps
// the entries that start with what was typed, without the words of the files.
export function suggestions(h) {
  let doc, shown = [], session = 1000;
  return {
    async suggest(target, options) {
      doc = target;
      const { path, version, anchor, activePosition: position } = doc;
      h.send({ type: 'complete', session: ++session, path, version, position, anchor, ...options });
      const line = doc.text.split(/\r?\n/)[position.line].toLowerCase();
      shown = (await h.next('completions')).items.filter(({ kind, start, filter, label }) =>
        kind !== 18 && (filter ?? label).toLowerCase().startsWith(line.slice(start, position.character)));
      return shown;
    },
    async accept(label = shown[0].label) {
      const { id } = shown.find(item => item.label === label);
      h.send({ type: 'acceptCompletion', session, id, version: doc.version, position: doc.activePosition, anchor: doc.anchor });
      return h.next('completionEdit');
    },
  };
}

// Waits for a state of the Testing view. Its `log` is what the newest run,
// or the one that is shown, wrote with its messages.
export function testStates(h) {
  const runs = new Map();
  return async function until(matches) {
    for (;;) {
      const { snapshot } = await h.next('testing');
      while (h.pendingTypes().includes('testResults')) {
        const { runs: changed, removed } = await h.next('testResults');
        for (const run of changed) {
          const log = [...run.output.map(o => o.text), ...run.tests.flatMap(test => test.messages.filter(m => m.text !== undefined)
            .map(m => `${test.label}: ${m.text}\n` + (m.expected === undefined ? '' : `Expected: ${m.expected}\nActual: ${m.actual}\n`)))];
          // Only changes arrive, so what came before them is kept.
          const past = runs.get(run.id);
          const tests = new Map(past?.tests.map(test => [test.id, test]));
          for (const test of run.tests) {
            tests.set(test.id, { ...test, messages: [...tests.get(test.id)?.messages ?? [], ...test.messages] });
          }
          runs.set(run.id, { ...run, tests: [...tests.values()], output: [...past?.output ?? [], ...run.output],
            wrote: (past?.wrote ?? '') + log.join('') });
        }
        for (const id of removed) runs.delete(id);
      }
      const newest = [...runs.values()].reduce((a, b) => a?.order > b.order ? a : b, undefined);
      const run = snapshot.historical ? runs.get(snapshot.historical.id) : newest;
      snapshot.log = run ? run.tasks.map(t => t.name + '\n').join('') + run.wrote : '';
      snapshot.run = run;
      if (matches(snapshot)) return snapshot;
    }
  };
}

// `handle` takes events before a test sees them, if it returns something.
// With `matchers` the test answers how to read the output of its tasks.
export async function launch(t, { dir, root, hosts, env, preload, handle, matchers }, ...extensions) {
  const observe = process.env.CODE_GPUI_PROTOCOL_TRACE ? ['--import', './protocol/observe.mjs'] : [];
  if (preload) observe.push('--import', preload);
  const child = spawn(process.execPath, [...observe, '--experimental-vm-modules', 'dist/host.mjs', root, ...extensions], {
    env: { ...process.env, CODE_GPUI_NO_INTERNET: '1', ...env, CODE_GPUI_DATA_DIR: join(dir, 'state') },
  });
  // Some error-path tests intentionally leave the host running. Close stdin
  // first so it can reap tasks, then bound teardown even if an extension hangs.
  const exited = once(child, 'close');
  async function shutdown() {
    if (!child.stdin.writableEnded) child.stdin.end();
    const force = setTimeout(() => child.kill('SIGKILL'), 5000);
    try { return await exited; }
    finally { clearTimeout(force); }
  }
  if (hosts) hosts.push(shutdown);
  else t.after(shutdown);
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let log = '';
  child.stderr.setEncoding('utf8').on('data', chunk => { log += chunk; });
  const queue = [];
  /** The next event of a type, or of one of several. */
  async function next(...types) {
    const wanted = event => types.includes(event.type);
    const timeout = setTimeout(() => child.kill('SIGKILL'), 10000);
    try {
      while (!queue.some(wanted)) {
        const { value, done } = await lines.next();
        if (done) assert.fail(`Expected ${types.join(' or ')}. Queued ${JSON.stringify(queue)}. Log ${log}`);
        const event = JSON.parse(value);
        if (handle?.(event)) continue;
        if (event.type === 'systemProxy' && !wanted(event)) {
          result(event, 'DIRECT');
          continue;
        }
        if (!matchers && event.placeholder?.startsWith('Select for which kind of errors')) {
          result(event, [0]);
          continue;
        }
        // A modal error is an interactive request awaiting an answer.
        if (event.type === 'message' && event.level === 'error') {
          if (!types.includes('error')) assert.fail(event.text + '\n' + log);
          event.type = 'error';
        }
        queue.push(event);
      }
      return queue.splice(queue.findIndex(wanted), 1)[0];
    } finally { clearTimeout(timeout); }
  }
  const send = event => child.stdin.write(JSON.stringify(event) + '\n');
  const ready = await next('ready');
  // Somebody chooses rows or types a text, and presses Enter. Without `ok` they press Escape.
  function result(request, value, ok = true) {
    const live = request.options?.live;
    if (!live) return send({ type: 'result', requestId: request.requestId, ok, value });
    const tell = (action, value) => send({ type: 'quickInput', ...live, action, value });
    if (!ok) return tell('hide');
    if (typeof value === 'string') tell('value', value);
    else if (Array.isArray(value)) tell('selection', value);
    else tell('active', [value]);
    tell('accept');
  }
  /** The next list that has all of its rows. */
  async function rows() {
    let list;
    do list = await next('pick'); while (list.options?.busy);
    return list;
  }
  /** Chooses a row of the next list: its label, its place or a test for it. */
  async function take(wanted) {
    const list = await rows();
    const row = list.items[wanted] ?? list.items.find(typeof wanted === 'function' ? wanted : row => row.label === wanted);
    assert.ok(row, wanted + ' is not in ' + JSON.stringify(list.items));
    result(list, list.options?.live ? [row.handle] : row.handle);
    return list;
  }
  // Somebody reads it and closes it.
  async function told() {
    const event = await next('message');
    if (event.requestId) result(event, null, false);
    return event;
  }
  // Debugging can't start, and a dialog says why. Chooses one of its buttons or closes it.
  async function refused(why, choice) {
    const dialog = await next('modalMessage');
    assert.equal(dialog.level, 'error');
    if (typeof why === 'string') assert.equal(dialog.text, why);
    else assert.match(dialog.text, why);
    const names = dialog.buttons.map(({ label }) => label.replace('&', ''));
    const button = dialog.buttons[names.indexOf(choice)];
    assert.ok(button || !choice, choice + ' is not in ' + JSON.stringify(names));
    result(dialog, button?.handle, !!button);
    return names;
  }
  return {
    send, next, ready, result, told, refused, take, rows,
    pendingTypes: () => queue.map(event => event.type),
    command: id => send({ type: 'command', id, args: [] }),
    /** Extensions that open a page wait for its tab. */
    showPage: ({ id, title, viewType, custom: { path } }) =>
      send({ type: 'tabs', active: 0, tabs: [{ id: 'custom:' + id, kind: 'custom', path, viewType, title }] }),
    /** The code and the signal that the process ends with. */
    ended: exited,
    message: async () => JSON.parse((await told()).text),
    async crash() {
      child.kill('SIGKILL');
      await exited;
    },
    async stop(expectedError) {
      const [code] = await shutdown();
      assert.equal(code, 0, log);
      assert.doesNotMatch(expectedError ? log.replace(expectedError, '') : log, /Unknown (method|actor)|Error:/);
      return log;
    },
  };
}
