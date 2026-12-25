// The settings for tasks, as in `task.contribution.ts` of Code - OSS.
export const taskDefaults = {
  'task.autoDetect': 'on', 'task.saveBeforeRun': 'always', 'task.problemMatchers.neverPrompt': false,
  'task.quickOpen.detail': true, 'task.quickOpen.history': 30, 'task.quickOpen.skip': false, 'task.quickOpen.showAll': false,
  'task.notifyWindowOnTaskCompletion': 60000, 'task.verboseLogging': false,
};
/** Of these, a profile can bring switches, one of some values, and numbers with their limits. */
export const taskToggles = ['task.quickOpen.detail', 'task.quickOpen.skip', 'task.quickOpen.showAll', 'task.verboseLogging'];
export const taskVariants = [['task.autoDetect', ['on', 'off']], ['task.saveBeforeRun', ['always', 'never', 'prompt']],
  ['task.problemMatchers.neverPrompt', [true, false]]];
export const taskRanges = [['task.quickOpen.history', [0, 30]], ['task.notifyWindowOnTaskCompletion', [-1, 2147483647]]];
