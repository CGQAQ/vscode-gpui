// Keep a locator, never a resolved plan, user input or approval. A provider
// may regenerate the execution on each fetch. The same label can also belong
// to another workspace folder or an unrelated provider.
import { isDeepStrictEqual } from 'node:util';
import { URI } from 'vs/base/common/uri.js';
import { inputDefinitions } from './inputs.mjs';

export function identity(task) {
  const { scope, extensionId, label } = task.source;
  return JSON.stringify([
    typeof scope === 'object' && scope ? URI.revive(scope).toString() : scope,
    extensionId, label, task.name, !!task[inputDefinitions],
  ]);
}

export function rememberTask(task, discovered, run) {
  // A task constructed directly by an extension may have no definition in
  // the workspace or any provider. Rebuild its plan from the original DTO.
  if (!discovered) return {
    direct: task.execution?.customExecution ? { ...task, _id: 'gpui-replay:' + run } : task,
  };
  return { key: identity(task), definition: task.definition, name: task.name, id: task._id };
}

export async function refreshTask(saved, fetchTasks) {
  if (saved.direct) return saved.direct;
  // A provider can return several identically named tasks in one folder.
  // Match the definition even if only a different sibling remains.
  const candidates = (await fetchTasks(undefined, true)).filter(task =>
    identity(task) === saved.key && isDeepStrictEqual(task.definition, saved.definition));
  if (candidates.length === 1) return candidates[0];
  const exact = candidates.filter(task => task._id === saved.id);
  if (exact.length === 1) return exact[0];
  return undefined;
}

// Accept a label, source-prefixed label or the task identifier used by
// workbench.action.tasks.runTask. A partial filter only narrows the picker.
export function matchesTask(task, filter, partial = false) {
  if (filter == null) return true;
  const text = typeof filter === 'string' ? filter : filter.task;
  if (typeof filter === 'object') {
    if (typeof filter.type !== 'string' && typeof filter.task !== 'string') return false;
    for (const [key, value] of Object.entries(filter)) {
      if (key === 'task' && typeof value === 'string') continue;
      if (!isDeepStrictEqual(task.definition[key], value)) return false;
    }
  } else if (typeof filter !== 'string') return false;
  if (typeof text !== 'string') return true;
  return [task.name, task.source.label + ': ' + task.name, task.definition.task]
    .some(value => typeof value === 'string' && (partial
      ? value.toLowerCase().includes(text.toLowerCase()) : value === text));
}
