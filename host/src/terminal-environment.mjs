import { EnvironmentVariableMutatorType as Kind } from 'vs/platform/terminal/common/environmentVariable.js';
import { MergedEnvironmentVariableCollection } from 'vs/platform/terminal/common/environmentVariableCollection.js';
import { serializeEnvironmentVariableCollections } from 'vs/platform/terminal/common/environmentVariableShared.js';
import { allFolders } from './workspace.mjs';

// The place of VS Code for them, which is there for each workspace.
const place = 'workbench/terminal.integrated.environmentVariableCollectionsV2';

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
// Another computer gets them as they are, because only it knows its variables.
export function createTerminalEnvironment({ api, workspace, extensions, storage, log, send, far }) {
  const collections = new Map();
  const name = id => extensions.find(({ identifier }) => identifier.value === id)?.displayName || id;
  const merge = () => new MergedEnvironmentVariableCollection(collections);
  let timer;
  let last;
  // The shells of the next start have the variables before the extension runs.
  let stored = '[]';
  function store() {
    const all = [...collections].filter(([, { persistent }]) => persistent)
      .map(([extension, { map, descriptionMap }]) => ({ extension, collection: [...map], description: [...descriptionMap] }));
    const text = JSON.stringify(all);
    if (text === stored) return;
    stored = text;
    try { storage.$setValue(false, place, all); }
    catch (error) { log('Could not store the variables for terminals. ' + error.message); }
  }
  function tell() {
    timer = undefined;
    store();
    const merged = merge();
    // The window finds the one of a folder by its number.
    const folders = far?.folder ? [{ index: 0 }] : allFolders(workspace);
    const scopes = folders.length ? folders.map(workspaceFolder => ({ workspaceFolder })) : [undefined];
    const all = scopes.map(scope => contribution(merged, scope, name));
    if (far) all[0].raw = serializeEnvironmentVariableCollections(collections);
    const text = JSON.stringify(all);
    // At first the workbench knows of nothing either.
    if (text === last || last === undefined && all.every(({ changes }) => !changes.length)) return;
    last = text;
    send({ type: 'terminalEnvironment', folders: all });
  }
  function refresh() {
    clearTimeout(timer);
    timer = setTimeout(tell, 100);
    timer.unref();
  }
  return {
    collections, merged: merge, refresh, store,
    set(id, persistent, entries, descriptions) {
      if (entries?.length) collections.set(id, { persistent, map: new Map(entries), descriptionMap: new Map(descriptions) });
      else collections.delete(id);
      refresh();
    },
    start() {
      let all;
      try { all = JSON.parse(storage.$initializeExtensionStorage(false, place) ?? '[]'); }
      catch (error) { return log('Could not read the variables for terminals. ' + error.message); }
      stored = JSON.stringify(all);
      all = all.filter(({ extension }) => extensions.some(({ identifier }) => identifier.value === extension));
      for (const { extension, collection, description } of all) {
        collections.set(extension, { persistent: true, map: new Map(collection), descriptionMap: new Map(description) });
      }
      if (!all.length) return;
      api.$initEnvironmentVariableCollections(all.map(({ extension, collection }) => [extension, collection]));
      tell();
    },
  };
}
