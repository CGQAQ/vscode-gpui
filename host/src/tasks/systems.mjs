import { access, constants } from 'node:fs/promises';
import { basename, delimiter, dirname, resolve } from 'node:path';
import { firstFolder } from '../workspace.mjs';

// The base extension host registers CustomExecution first. Its Node subclass
// supplies platform details and the remaining capabilities in later RPCs.
export function createTaskSystems(api, workspace, menus) {
  const systems = new Map();
  const first = firstFolder(workspace);
  const local = workspace.folders.every(folder => folder.uri.scheme === 'file');
  let custom = false, shell = false, processTasks = false;

  function system(uri = first) {
    const entry = systems.get(uri.scheme);
    if (entry?.platform === 'Web' || entry?.scheme === uri.scheme &&
        (!entry.authority || entry.authority === uri.authority)) return entry;
  }

  return {
    service: {
      $registerTaskSystem(scheme, info) {
        // A web host registers before knowing the workspace scheme. It must
        // never shadow the native task system for a workspace.
        if (info.platform === 'Web') {
          scheme = first.scheme;
          if (systems.has(scheme)) return;
        }
        systems.set(scheme, info);
      },
      async $registerSupportedExecutions(supportsCustom, supportsShell, supportsProcess) {
        if (supportsCustom !== undefined) custom = supportsCustom;
        if (supportsShell !== undefined) shell = local && supportsShell;
        if (supportsProcess !== undefined) processTasks = local && supportsProcess;
        menus.setTaskContext({
          customExecutionSupported: custom, shellExecutionSupported: shell,
          processExecutionSupported: processTasks, taskCommandsRegistered: true,
        });
      },
    },
    platform(uri) { return system(uri)?.platform ?? process.platform; },
    supports(task) {
      if (!task.execution) return true; // Compounds and unresolved definitions.
      if (task.execution.customExecution) return custom;
      return task.execution.process != null ? processTasks : shell;
    },
    async jsonSupported() {
      return !!system() && shell && processTasks && await api.$jsonTasksSupported();
    },
    async resolveVariables(uri, variables) {
      const values = new Map();
      if (!variables.length || !system(uri)) return values;
      const resolved = await api.$resolveVariables(uri, { variables });
      for (const token of variables) {
        const value = resolved.variables[token];
        if (typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean') {
          values.set(token.slice(2, -1), String(value));
        }
      }
      return values;
    },
    async resolveExecutable(uri, plan) {
      if (!system(uri) || basename(plan.executable) !== plan.executable) return;
      const path = plan.env.PATH;
      if (!path) return;
      const directories = path.split(delimiter).map(dir => resolve(plan.cwd, dir));
      const found = await api.$findExecutable(plan.executable, plan.cwd, directories);
      // Upstream falls back to cwd even when it is absent from PATH. A local
      // workspace file must not silently replace a missing command.
      if (!found || !directories.includes(dirname(found))) return;
      // The host lookup checks existence only. Preserve the OS search when
      // the first match is not executable but a later one might be.
      try { await access(found, constants.X_OK); }
      catch { return; }
      plan.executable = found;
    },
  };
}
