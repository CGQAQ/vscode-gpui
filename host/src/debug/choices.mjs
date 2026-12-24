// What the user can start: the configurations and compounds of all folders,
// in the order of Code - OSS. Pickers and the title of Run and Debug show them.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { getVisibleAndSorted } from 'vs/workbench/contrib/debug/common/debugUtils.js';

const DYNAMIC = 'onDebugDynamicConfigurations';

/** The part of a file with configurations and compounds. */
export function configurations(file, workspaceFile = false) {
  if (!existsSync(file)) return {};
  const errors = [];
  const value = parse(readFileSync(file, 'utf8').replace(/^\uFEFF/, ''), errors, { allowTrailingComma: true });
  if (errors.length) throw new Error('Invalid debug configuration file: ' + file);
  if (workspaceFile && value?.launch === undefined) return {};
  const launch = workspaceFile ? value.launch : value;
  if (launch?.configurations === undefined && Array.isArray(launch?.compounds)) launch.configurations = [];
  if (!Array.isArray(launch?.configurations) || !Array.isArray(launch.compounds ?? [])) throw new Error('Invalid launch configurations in ' + file);
  return launch;
}

// Show the effective program and adapter type in the native picker, including
// platform-specific launch settings.
export function platformOptions(value) {
  const platform = process.platform === 'darwin' ? 'osx' : process.platform === 'win32' ? 'windows' : 'linux';
  const own = value?.[platform];
  const config = { ...value, ...own };
  if (own?.presentation) config.presentation = { ...value.presentation, ...own.presentation };
  delete config.osx;
  delete config.linux;
  delete config.windows;
  return config;
}

export function optionsOf({ configurations: configs = [], inputs, compounds = [] }, folder) {
  const options = [];
  for (const candidate of configs) {
    const config = platformOptions(candidate);
    if (!config.type || typeof config.type !== 'string' ||
        (config.name !== undefined && typeof config.name !== 'string')) throw new Error('Invalid debug configuration');
    options.push({ config, folder, inputs });
  }
  for (const compound of compounds) {
    if (typeof compound?.name !== 'string' || !compound.name.trim()) throw new Error('Invalid debug compound');
    options.push({ compound, folder });
  }
  return options;
}

export const launchPath = folder => join(folder.uri.fsPath, '.vscode', 'launch.json');
const nameOf = ({ compound, config }) => compound?.name ?? (config.name || config.type);
const folderOf = ({ folder }) => folder?.uri.toString();
/** The words by which the window remembers an option. */
export const targetOf = item => ({ name: nameOf(item), folder: folderOf(item) });
export const isSame = (item, target) => !!target && nameOf(item) === target.name && folderOf(item) === (target.folder || undefined);

/** Without the hidden ones, in the groups and the order that `presentation` asks for. */
export function visible(options) {
  const rows = options.map(option => ({ option, presentation: (option.compound ?? option.config).presentation }));
  return getVisibleAndSorted(rows).map(({ option }) => option);
}

export function launchChoices({ workspace, contributions, extensions, providers, activate, api, request, addConfiguration }) {
  function scopeLabel(folder) {
    if (!folder) return workspace.configuration ? 'Workspace' : '';
    if (workspace.folders.length === 1 && !workspace.configuration) return '';
    if (workspace.folders.some(other => other !== folder && other.name === folder.name)) {
      return folder.name + ' (' + folder.uri.fsPath + ')';
    }
    return folder.name;
  }

  /** All that the files of these folders have, and of the workspace if there is no single folder. */
  function fromFiles(folders, isScoped) {
    const options = folders.flatMap(folder => optionsOf(configurations(launchPath(folder)), folder));
    if (!isScoped && workspace.configuration) options.push(...optionsOf(configurations(workspace.configuration.fsPath, true)));
    return options;
  }

  // What the user started or chose last. The window keeps it for the next time.
  let recent;

  /** What Run and Debug offers to start: the last choice, or the first configuration. */
  function current(target) {
    if (target) recent = target;
    try {
      const options = visible(fromFiles(workspace.folders));
      const option = options.find(item => isSame(item, recent)) ?? options[0];
      return option && { ...targetOf(option), scope: scopeLabel(option.folder) || undefined };
    } catch {
      // The start tells what is wrong with the file.
    }
  }

  /** Debuggers that find configurations by themselves. */
  function dynamicTypes() {
    const types = new Set();
    for (const { activationEvents = [], contributes } of extensions) {
      const own = activationEvents.filter(event => event.startsWith(DYNAMIC + ':')).map(event => event.slice(DYNAMIC.length + 1));
      const [first] = contributes?.debuggers ?? [];
      if (!own.length && first?.type && activationEvents.includes(DYNAMIC)) own.push(first.type);
      for (const type of own) types.add(type);
    }
    for (const { type, dynamic } of providers.values()) if (dynamic) types.add(type);
    return [...types];
  }

  async function findDynamic(type, token) {
    await activate(DYNAMIC);
    await activate(DYNAMIC + ':' + type);
    const options = [];
    for (const [handle, provider] of providers) {
      if (!provider.dynamic || provider.type !== type) continue;
      for (const folder of workspace.folders) {
        const found = await api.$provideDebugConfigurations(handle, folder.uri, token);
        options.push(...optionsOf({ configurations: found ?? [] }, folder));
      }
      break;
    }
    const { ok, value } = await request({ type: 'pick', title: 'Run and Debug', placeholder: 'Select Launch Configuration',
      items: options.map((option, handle) => ({ handle, label: nameOf(option), description: scopeLabel(option.folder) })) }, token);
    // The files do not have it, so it cannot be found by its name later.
    return ok && options[value] && { ...options[value], isDynamic: true };
  }

  function row(option) {
    const { config, compound, folder } = option;
    const targets = compound && Array.isArray(compound.configurations)
      ? compound.configurations.map(ref => typeof ref === 'string' ? ref : ref?.folder + '/' + ref?.name) : [];
    const details = compound ? ['Compound', ...targets] : [config.type, config.request, config.program];
    return { option, label: nameOf(option), description: [scopeLabel(folder), ...details].filter(Boolean).join(' · ') };
  }

  /** The rows that Code - OSS has around the configurations of the files. */
  function browse(rows) {
    const at = rows.findIndex(({ option }) => isSame(option, recent));
    const [last] = at < 0 ? [] : rows.splice(at, 1);
    const isShared = workspace.folders.length > 1 || !!workspace.configuration;
    const places = workspace.configuration ? [...workspace.folders, undefined] : workspace.folders;
    return [
      ...last ? [{ ...last, group: 'Most Recent' }] : [],
      ...rows.map(row => ({ ...row, group: 'launch.json' })),
      ...dynamicTypes().map(type => ({ group: 'contributed', run: token => findDynamic(type, token),
        label: (contributions.find(item => item.type === type && item.label)?.label ?? type) + '…' })),
      ...places.map(folder => ({ group: 'configure', alwaysShow: true, run: () => addConfiguration(folder),
        label: isShared ? 'Add Config (' + scopeLabel(folder) + ')…' : 'Add Configuration…' })),
    ];
  }

  /** The option that the user picks. The last one is ready to be taken again. */
  async function choose(options, { browses, query, placeholder }, token) {
    let rows = options.map(row);
    if (browses) rows = browse(rows);
    const active = rows.findIndex(({ option }) => option && isSame(option, recent));
    const { ok, value } = await request({
      type: 'pick', title: 'Run and Debug', placeholder, initialValue: query || undefined,
      options: active > 0 ? { active } : undefined,
      items: rows.map(({ label, description, group, alwaysShow }, handle) => ({ label, description, group, alwaysShow, handle })),
    }, token);
    const chosen = ok && Number.isInteger(value) ? rows[value] : undefined;
    return chosen?.run ? await chosen.run(token) || undefined : chosen?.option;
  }

  return { scopeLabel, fromFiles, current, choose };
}
