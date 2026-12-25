import { match } from 'vs/base/common/glob.js';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { taskFolder } from './configuration.mjs';
import { folderAround } from './computer.mjs';

/**
 * The tasks of a group to run at once if there is one, or to choose from. The
 * ones for files like the one in front come first, then the default ones.
 */
export function defaultTasks(tasks, file, workspace, computer) {
  const folder = file && folderAround(workspace, file, computer);
  if (folder) {
    const path = computer.paths.relative(computer.path(folder.uri), file).replaceAll('\\', '/');
    const fitting = tasks.filter(task => typeof task.group.isDefault === 'string' && taskFolder(task, workspace) === folder
      && match(task.group.isDefault, path, { ignoreCase: true }));
    if (fitting.length) return fitting;
  }
  let defaults = tasks.filter(task => task.group.isDefault === true);
  // The defaults of the workspace come before the one of the user.
  const near = defaults.filter(task => task.source.scope !== TaskScope.Global);
  if (near.length) defaults = near;
  const here = defaults.length > 1 && folder ? defaults.filter(task => taskFolder(task, workspace) === folder) : [];
  return here.length ? here : defaults;
}
