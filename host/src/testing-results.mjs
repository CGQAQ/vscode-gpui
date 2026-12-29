// What the Test Results view shows: each run with its tasks, tests, messages
// and output. The editor keeps all of it, so only changes are sent.
import { Buffer } from 'node:buffer';
import { stripIcons } from 'vs/base/common/iconLabels.js';
import { URI } from 'vs/base/common/uri.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { fileKey } from './texts.mjs';
import { say } from './words.mjs';
import { TestResultState as State, testResultStateToContextValues as names } from 'vs/workbench/contrib/testing/common/testTypes.js';

const KEEP = 32;

function place(location) {
  if (!location?.uri || !location.range) return;
  const uri = URI.revive(location.uri);
  const { startLineNumber, startColumn, endLineNumber, endColumn } = location.range;
  return { uri: uri.toString(), path: fileKey(uri),
    start: { line: startLineNumber - 1, character: startColumn - 1 },
    end: { line: endLineNumber - 1, character: endColumn - 1 } };
}

function content(message) {
  const rich = typeof message.message !== 'string';
  return {
    text: (rich ? message.message?.value ?? '' : message.message).toWellFormed(), markdown: rich,
    expected: message.expected?.toWellFormed(), actual: message.actual?.toWellFormed(),
    location: place(message.location),
    stack: (message.stackTrace ?? []).map(({ label, uri, position }) => ({
      label, at: place(uri && { uri, range: { startLineNumber: position?.lineNumber ?? 1, startColumn: position?.column ?? 1,
        endLineNumber: position?.lineNumber ?? 1, endColumn: position?.column ?? 1 } }),
      rough: !position || undefined,
    })),
  };
}

export function resultFeed({ send, runnable, menus }) {
  const runs = new Map();
  const finished = [];
  let removed = [];
  let order = 0;

  function begin(id, result, options) {
    runs.set(id, { result, options, order: ++order, tests: new Map(), output: [], written: new Map(), covered: new Set(), changed: true });
  }

  function test(id, testId) {
    const run = runs.get(id);
    if (!run) return;
    run.changed = true;
    if (!run.tests.has(testId)) run.tests.set(testId, []);
    return run.tests.get(testId);
  }

  function message(id, task, testId, value) {
    test(id, testId)?.push({ task, source: menus.keepsMessages ? value : undefined, ...content(value) });
  }

  // Tests remember which part of the output of their task they wrote.
  function output(id, task, value, testId, location) {
    const run = runs.get(id);
    if (!run) return;
    const text = value.toWellFormed();
    const from = run.written.get(task) ?? 0;
    const to = from + Buffer.byteLength(text);
    run.written.set(task, to);
    const at = place(location);
    run.output.push({ task, text, at: testId ? undefined : at });
    run.changed = true;
    if (testId) test(id, testId).push({ task, from, to, at });
  }

  function patch(id, { result, options, order, tests, output, covered }) {
    const index = id => result.tasks.findIndex(task => task.id === id);
    return menus.run(id, result, {
      id, order, name: result.name, running: result.completedAt === undefined,
      continuous: !!options.continuous, quiet: options.preserveFocus === true,
      tasks: result.tasks.map(({ id, name, ctrlId, running }) =>
        ({ name: name || say('Unnamed Task'), controller: ctrlId, running, coverage: covered.has(id) })),
      tests: [...tests].flatMap(([testId, messages]) => {
        const entry = result.getStateById(testId);
        if (!entry) return [];
        const parents = [];
        for (let key = TestId.parentId(testId); key && !TestId.isRoot(key); key = TestId.parentId(key)) {
          const label = result.getStateById(key)?.item.label;
          if (!label) break;
          parents.push(stripIcons(label).trim());
        }
        return { id: testId, label: stripIcons(entry.item.label).trim(), parents, at: place(entry.item), ...runnable(testId),
          states: entry.tasks.map(({ state }) => names[state]),
          messages: messages.map(m => ({ ...m, task: index(m.task) })).filter(m => m.task >= 0) };
      }),
      output: output.map(o => ({ ...o, task: index(o.task) })).filter(o => o.task >= 0),
    });
  }

  function flush() {
    const list = [];
    for (const [id, run] of runs) {
      if (!run.changed) continue;
      list.push(patch(id, run));
      Object.assign(run, { tests: new Map(), output: [], changed: false });
      if (run.result.completedAt !== undefined) runs.delete(id);
    }
    menus.forget(removed);
    menus.flush();
    if (list.length || removed.length) send({ type: 'testResults', runs: list, removed });
    removed = [];
  }

  function finish(id) {
    if (!runs.has(id)) return;
    runs.get(id).changed = true;
    finished.unshift(id);
    removed.push(...finished.splice(KEEP));
  }

  return {
    begin, message, output, flush, finish,
    /** Results of an earlier window, the latest one first. They open nothing. */
    restore(results) {
      for (const result of [...results].reverse()) {
        begin(result.id, result, { ...result.request, preserveFocus: true });
        for (const { item, computedState } of result.tests) if (computedState !== State.Unset) test(result.id, item.extId);
        finish(result.id);
      }
    },
    touch(id, testId) { if (testId) test(id, testId); else if (runs.has(id)) runs.get(id).changed = true; },
    covered(id, task) {
      const run = runs.get(id);
      if (run && !run.covered.has(task)) { run.covered.add(task); run.changed = true; }
    },
    clear() { removed.push(...finished.splice(0)); },
  };
}
