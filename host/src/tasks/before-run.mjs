// What comes before a task: unsaved files are saved, and for a task that
// nobody told how to read its output, a question for a problem matcher.
import { say } from '../words.mjs';
import { taskFolder } from './configuration.mjs';
import { place } from './customize.mjs';
import { taskMatchers } from './matchers.mjs';

/** Saves the editors as `task.saveBeforeRun` says. Gives whether a task can be another one now. */
export function saving({ setting, isDirty, saveAll, ask }) {
  return async always => {
    const mode = always ? 'always' : setting('task.saveBeforeRun');
    if (mode === 'never') return false;
    const changes = isDirty();
    if (mode === 'prompt' && changes) {
      const answer = await ask('info', say('Save all editors?'), say('Do you want to save all editors before running the task?'),
        [{ handle: 0, title: '&&Save' }, { handle: 1, title: say("Do&&n't Save"), isCloseAffordance: true }]);
      if (answer !== 0) return false;
    }
    await saveAll();
    return changes;
  };
}

/** Whether the question is for this task. As in Code - OSS, a group answers it unless only the name of the task gave it. */
export function asksForMatcher(task, never, workspace) {
  if (never === true || never?.[task.definition.type]) return false;
  const at = task[place];
  if (!at && !taskFolder(task, workspace) || task.group && !at?.isGuessedBuild) return false;
  return !(at?.hasMatcher || task.hasDefinedMatchers || task.problemMatchers?.length || task[taskMatchers]?.length);
}

/** The answer: what to write for the task, a kind to never ask for again, or `learn`. */
export async function askForMatcher(kind, matchers, choose) {
  const rows = matchers.map(({ name, label, watching }) => ({
    label, description: label === name ? undefined : '$' + name,
    writes: { problemMatcher: ['$' + name], ...watching ? { isBackground: true } : {} },
  })).sort((a, b) => a.label.localeCompare(b.label));
  if (!rows.length) return {};
  const { chosen: [row] = [] } = await choose({
    placeholder: say('Select for which kind of errors and warnings to scan the task output'),
    items: [
      { label: say('Continue without scanning the task output') },
      { label: say('Never scan the task output for this task'), writes: { problemMatcher: [] } },
      { label: say`Never scan the task output for ${kind} tasks`, never: kind },
      { label: say('Learn more about scanning the task output'), learn: true },
      { separator: true, label: 'associate' }, ...rows,
    ],
  }) ?? {};
  return row ?? {};
}
