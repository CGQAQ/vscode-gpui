import { EnvironmentVariableMutatorType as Kind } from 'vs/platform/terminal/common/environmentVariable.js';
import { MergedEnvironmentVariableCollection } from 'vs/platform/terminal/common/environmentVariableCollection.js';

const change = ({ type, variable, value }) => type === Kind.Prepend ? `${variable}=${value}\${env:${variable}}`
  : type === Kind.Append ? `${variable}=\${env:${variable}}${value}` : `${variable}=${value}`;

// What extensions add to the shells of one workspace folder. The report is the
// text of "Show Environment Contributions" in VS Code.
function contribution(merged, scope, name) {
  const mutators = [...merged.getVariableMap(scope).values()].flat();
  const usual = merged.getDescriptionMap(undefined);
  const special = scope ? merged.getDescriptionMap(scope) : new Map();
  const about = {};
  let report = '# Terminal Environment Changes';
  for (const id of merged.collections.keys()) {
    const own = mutators.filter(mutator => mutator.extensionIdentifier === id);
    if (!own.length) continue;
    const texts = [usual.get(id), special.get(id) && special.get(id) + (usual.get(id) ? ' (workspace)' : '')].filter(Boolean);
    about[id] = [name(id), ...texts].join(': ');
    report += `\n\n## Extension: ${id}\n` + texts.map(text => `\n${text}\n`).join('')
      + own.map(mutator => `\n- \`${change(mutator)}\``).join('');
  }
  const changes = mutators.map(({ extensionIdentifier, variable, value, type, options }) => ({
    extension: extensionIdentifier, variable, value, kind: type,
    create: options?.applyAtProcessCreation ?? true, scripts: options?.applyAtShellIntegration ?? false,
  }));
  return { changes, about, report };
}

// The shells of the workbench get the variables of extensions too, but only
// the workbench starts them. An extension often changes several in a row.
export function createTerminalEnvironment({ collections, workspace, extensions, send }) {
  const name = id => extensions.find(({ identifier }) => identifier.value === id)?.displayName || id;
  let timer;
  let last;
  function tell() {
    timer = undefined;
    const merged = new MergedEnvironmentVariableCollection(collections);
    const scopes = workspace.folders.length ? workspace.folders.map(workspaceFolder => ({ workspaceFolder })) : [undefined];
    const folders = scopes.map(scope => contribution(merged, scope, name));
    const text = JSON.stringify(folders);
    // At first the workbench knows of nothing either.
    if (text === last || last === undefined && folders.every(folder => !folder.changes.length)) return;
    last = text;
    send({ type: 'terminalEnvironment', folders });
  }
  return {
    refresh() {
      clearTimeout(timer);
      timer = setTimeout(tell, 100);
      timer.unref();
    },
  };
}
