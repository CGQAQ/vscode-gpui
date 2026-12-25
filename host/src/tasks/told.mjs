// What extensions see of a task: the same as from Code - OSS, which fills in
// its defaults and has other names for what comes from a file.
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { looks } from './looks.mjs';
import { fileScope } from './configuration.mjs';

const reveals = ['always', 'silent', 'never'], panels = ['shared', 'dedicated', 'new'], problems = ['never', 'onproblem', 'always'];
const number = (names, name) => names.indexOf(name) + 1;

/** Whether tasks.json or a workspace file has the task, or changes it. */
const isInFile = task => fileScope in task;

function presentation(task) {
  const { echo, focus, clear, reveal, panel, problems: found, close, tellsReuse, keepsName, group } = looks(task);
  return { echo, focus, clear, reveal: number(reveals, reveal), panel: number(panels, panel), revealProblems: number(problems, found),
    showReuseMessage: tellsReuse, preserveTerminalName: keepsName, ...(close ? { close } : {}), ...(group ? { group } : {}) };
}

/** Code - OSS takes the first folder for the whole workspace. It has no place
 * for tasks of the user and of a workspace file. */
function sourceOf(task, folders) {
  if (isInFile(task)) {
    const scope = task[fileScope];
    return scope?.scheme ? { label: 'Workspace', extensionId: '$core', scope } : { label: 'Workspace' };
  }
  const { scope, ...source } = task.source;
  if (scope?.scheme) return task.source;
  return { ...source, scope: scope === TaskScope.Global || !folders.length ? TaskScope.Global : folders[0].uri };
}

export function told(task, { folders }) {
  const { group, runOptions, compound } = task, source = sourceOf(task, folders);
  let { execution } = task;
  if (execution && !execution.customExecution && source.scope?.scheme && !execution.options?.cwd) {
    execution = { ...execution, options: { ...execution.options, cwd: '${workspaceFolder}' } };
  }
  return { ...task, source, execution,
    // A pattern of files is only for the command that runs the task.
    group: group && { ...group, isDefault: group.isDefault === true },
    runOptions: { reevaluateOnRerun: true, ...runOptions },
    presentationOptions: execution ? presentation(task) : undefined,
    ...(compound ? { definition: { type: '$composite', id: task._id } } : {}) };
}
