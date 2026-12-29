// What the user can start: the configurations and compounds of all folders,
// in the order of Code - OSS. Pickers and the title of Run and Debug show them.
import { parse } from 'vs/base/common/json.js';
import { URI } from 'vs/base/common/uri.js';
import { getVisibleAndSorted } from 'vs/workbench/contrib/debug/common/debugUtils.js';
import { keyOf } from '../texts.mjs';
import { say } from '../words.mjs';
import { isMulti } from '../workspace.mjs';

const DYNAMIC = 'onDebugDynamicConfigurations';

/** The folder of what the settings of the user can start. */
const USER = 'user';

/** The entries with a name. One that another entry has too gets a number. */
function named(list) {
  const seen = new Map();
  return (Array.isArray(list) ? list : []).filter(item => typeof item?.name === 'string').map(item => {
    const count = seen.get(item.name) ?? 0;
    seen.set(item.name, count + 1);
    return count ? { ...item, name: item.name + ' (' + count + ')' } : item;
  });
}

/** What somebody wrote about launches, without the entries that nobody can start. */
export const launchSection = value => ({
  configurations: named(value?.configurations), inputs: value?.inputs,
  compounds: named(value?.compounds).filter(({ configurations }) => Array.isArray(configurations) && configurations.length),
});

/** The part of a file with configurations and compounds. A mistake loses only what is around it. */
export function configurations(text, workspaceFile = false) {
  if (text === undefined) return launchSection();
  const value = parse(text.replace(/^\uFEFF/, ''), [], { allowTrailingComma: true });
  return launchSection(workspaceFile ? value?.launch : value);
}

// Show the effective program and adapter type in the native picker, including
// platform-specific launch settings.
export function platformOptions(value, platform) {
  const own = value?.[{ darwin: 'osx', win32: 'windows' }[platform] ?? 'linux'];
  const config = { ...value, ...own };
  if (own?.presentation) config.presentation = { ...value.presentation, ...own.presentation };
  delete config.osx;
  delete config.linux;
  delete config.windows;
  return config;
}

export function optionsOf({ configurations: configs = [], inputs, compounds = [] }, platform, folder, isUser) {
  return [
    ...configs.filter(item => item && typeof item === 'object')
      .map(item => ({ config: platformOptions(item, platform), folder, inputs, isUser })),
    ...compounds.map(compound => ({ compound, folder, isUser })),
  ];
}

/** How the window names the file with the configurations of a folder. */
export const launchPath = folder => keyOf(URI.joinPath(folder.uri, '.vscode', 'launch.json'));
const nameOf = ({ compound, config }) => compound?.name ?? (config.name || config.type || '');
const folderOf = ({ folder, isUser }) => isUser ? USER : folder?.uri.toString();
/** The words by which the window remembers an option. */
export const targetOf = item => ({ name: nameOf(item), folder: folderOf(item) });
export const isSame = (item, target) => !!target && nameOf(item) === target.name && folderOf(item) === (target.folder || undefined);

/** Without the hidden ones, in the groups and the order that `presentation` asks for. */
export function visible(options) {
  const rows = options.map(option => ({ option, presentation: (option.compound ?? option.config).presentation }));
  return getVisibleAndSorted(rows).map(({ option }) => option);
}

/** The `launch` in the settings of the user. The other computer can have some of its own. */
export const ownLaunch = ({ userLocal, userRemote }) => (userRemote ? userLocal.merge(userRemote) : userLocal).getValue('launch');

/** `read` gives the text of a file, or nothing if there is no such file. */
export function launchChoices({ workspace, configuration, contributions, extensions, providers, activate, api, request, addConfiguration, computer, read }) {
  const options = (section, folder, isUser) => optionsOf(section, computer.platform, folder, isUser);
  const inFolder = async folder => configurations(await read(launchPath(folder)));
  const inWorkspace = async () => configurations(await read(keyOf(workspace.configuration)), true);

  function scopeLabel(folder, isUser) {
    if (!folder) return !workspace.configuration ? '' : isUser ? say('User Settings') : say('Workspace');
    if (!isMulti(workspace)) return '';
    if (workspace.folders.some(other => other !== folder && other.name === folder.name)) {
      return folder.name + ' (' + computer.path(folder.uri) + ')';
    }
    return folder.name;
  }

  /** What is not in a folder: in the file of the workspace, and in the settings of the user. */
  async function shared() {
    return [...workspace.configuration ? options(await inWorkspace()) : [], ...options(launchSection(ownLaunch(configuration)), undefined, true)];
  }

  /** All that the files of these folders have, and what is in no folder if there is no single one. */
  async function fromFiles(folders, isScoped) {
    const own = await Promise.all(folders.map(async folder => options(await inFolder(folder), folder)));
    return [...own.flat(), ...isScoped ? [] : await shared()];
  }

  /** What the place of an option has now. */
  const again = ({ folder, isUser }) => isUser ? launchSection(ownLaunch(configuration)) : folder ? inFolder(folder) : inWorkspace();

  // What the user started or chose last. The window keeps it for the next time.
  let recent;

  /** The last choice, or the first configuration. */
  async function latest() {
    const all = visible(await fromFiles(workspace.folders));
    return all.find(item => isSame(item, recent)) ?? all[0];
  }

  /** What Run and Debug offers to start. */
  async function current(target) {
    if (target) recent = target;
    const option = await latest();
    return option && { ...targetOf(option), type: option.config?.type, scope: scopeLabel(option.folder, option.isUser) || undefined };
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
    const all = [];
    for (const [handle, provider] of providers) {
      if (!provider.dynamic || provider.type !== type) continue;
      for (const folder of workspace.folders) {
        const found = await api.$provideDebugConfigurations(handle, folder.uri, token);
        all.push(...options({ configurations: found ?? [] }, folder));
      }
      break;
    }
    const { ok, value } = await request({ type: 'pick', title: say('Run and Debug'), placeholder: say('Select Launch Configuration'),
      items: all.map((option, handle) => ({ handle, label: nameOf(option), description: scopeLabel(option.folder, option.isUser) })) }, token);
    // The files do not have it, so it cannot be found by its name later.
    return ok && all[value] && { ...all[value], isDynamic: true };
  }

  function row(option) {
    const { config, compound, folder, isUser } = option;
    const targets = compound && Array.isArray(compound.configurations)
      ? compound.configurations.map(ref => typeof ref === 'string' ? ref : ref?.folder + '/' + ref?.name) : [];
    const details = compound ? ['Compound', ...targets] : [config.type, config.request, config.program];
    return { option, label: nameOf(option), description: [scopeLabel(folder, isUser), ...details].filter(Boolean).join(' · ') };
  }

  /** The rows that Code - OSS has around the configurations of the files. */
  function browse(rows) {
    const at = rows.findIndex(({ option }) => isSame(option, recent));
    const [last] = at < 0 ? [] : rows.splice(at, 1);
    const isShared = isMulti(workspace);
    const places = workspace.configuration ? [...workspace.folders, undefined] : workspace.folders;
    return [
      ...last ? [{ ...last, group: say('Most Recent') }] : [],
      ...rows.map(row => ({ ...row, group: 'launch.json' })),
      ...dynamicTypes().map(type => ({ group: 'contributed', run: token => findDynamic(type, token),
        label: (contributions.find(item => item.type === type && item.label)?.label ?? type) + '…' })),
      ...places.map(folder => ({ group: 'configure', alwaysShow: true, run: () => addConfiguration(folder),
        label: isShared ? say`Add Config (${scopeLabel(folder)})…` : say('Add Configuration…') })),
    ];
  }

  /** The option that the user picks. The last one is ready to be taken again. */
  async function choose(all, { browses, query, placeholder }, token) {
    let rows = all.map(row);
    if (browses) rows = browse(rows);
    const active = rows.findIndex(({ option }) => option && isSame(option, recent));
    const { ok, value } = await request({
      type: 'pick', title: say('Run and Debug'), placeholder, initialValue: query || undefined,
      options: active > 0 ? { active } : undefined,
      items: rows.map(({ label, description, group, alwaysShow }, handle) => ({ label, description, group, alwaysShow, handle })),
    }, token);
    const chosen = ok && Number.isInteger(value) ? rows[value] : undefined;
    return chosen?.run ? await chosen.run(token) || undefined : chosen?.option;
  }

  return { scopeLabel, options, shared, fromFiles, again, latest, current, choose };
}
