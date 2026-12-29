// The tasks that ran last in a workspace, and the rows that somebody pinned to
// the top of the list. Only what finds a task again is kept, never a command.
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { URI } from 'vs/base/common/uri.js';
import { replaceState } from '../profile-files.mjs';

/** Tasks with a command of their own. All others come from an extension. */
export const isPlain = type => type === 'shell' || type === 'process';

/** What tells one task from the others. */
export function trace(task, label, definition = task.definition) {
  const { scope, extensionId, label: source } = task.source;
  return JSON.parse(JSON.stringify({
    label, type: definition.type, definition, detail: task.detail, icon: task.icon, extensionId, source,
    scope: typeof scope === 'object' && scope ? URI.revive(scope).toString() : scope,
  }));
}

export const isSame = (a, b) => a.scope === b.scope && a.type === b.type
  && (a.label === b.label || !isPlain(a.type) && isDeepStrictEqual(a.definition, b.definition));

const isRow = (a, b) => a.label === b.label && a.description === b.description && a.detail === b.detail;
const isTrace = item => typeof item?.label === 'string' && typeof item.type === 'string' && item.definition?.type === item.type;

export function recentTasks(file) {
  function read() {
    let state;
    try { state = JSON.parse(readFileSync(file, 'utf8')); } catch {}
    const list = name => Array.isArray(state?.[name]) ? state[name] : [];
    return { recent: list('recent').filter(isTrace), pinned: list('pinned').filter(row => typeof row?.label === 'string'),
      starts: list('starts').filter(text => typeof text === 'string') };
  }
  function write(change) {
    try {
      mkdirSync(dirname(file), { recursive: true });
      replaceState(file, { ...read(), ...change });
    } catch {}
  }
  return {
    /** The newest first. */
    list: limit => limit ? read().recent.slice(-limit).reverse() : [],
    add(task, limit) {
      if (!limit) return;
      write({ recent: [...read().recent.filter(other => !isSame(other, task)), task].slice(-limit) });
    },
    remove(task) {
      write({ recent: read().recent.filter(other => !isSame(other, task)) });
    },
    /** Those of the rows that are pinned, in the order in which they came there. */
    pinned: rows => read().pinned.flatMap(pin => rows.find(row => isRow(pin, row)) ?? []),
    pin({ label, description, detail }, on) {
      const { pinned } = read(), row = { label, description, detail };
      const others = pinned.filter(other => !isRow(other, row));
      if (!on) write({ pinned: others });
      else if (others.length === pinned.length) write({ pinned: [...pinned, row] });
    },
    /** What no longer keeps a program from its start, by the text of the question. */
    starts: {
      has: text => read().starts.includes(text),
      add: text => write({ starts: [...read().starts, text].slice(-100) }),
    },
  };
}
