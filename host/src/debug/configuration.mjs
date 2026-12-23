import { collectInputs } from '../configuration-inputs.mjs';
import { existsSync, readFileSync } from 'node:fs';
import { basename, dirname, extname, join, relative, resolve, sep } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { URI } from 'vs/base/common/uri.js';
import { containingFolder, namedFolder } from '../workspace.mjs';

// Only read workspace settings on an explicit request to start debugging.
// Task references are handled separately by the native task approval flow.
function configurations(file, workspaceFile = false) {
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
function platformOptions(value) {
  const platform = process.platform === 'darwin' ? 'osx' : process.platform === 'win32' ? 'windows' : 'linux';
  const config = { ...value, ...value?.[platform] };
  delete config.osx;
  delete config.linux;
  delete config.windows;
  return config;
}

// DAP startDebugging reuses the requesting adapter. Apply platform overrides
// first so they cannot silently switch the reviewed request or debugger type.
export function childConfiguration(parent, args) {
  const { configuration, request } = args ?? {};
  if (!configuration || typeof configuration !== 'object' || Array.isArray(configuration) ||
      !['launch', 'attach'].includes(request)) throw new Error('Invalid child debug configuration');
  const config = platformOptions(configuration);
  return { ...config, request, type: parent.type, name: config.name || parent.name };
}

function substitute(config, workspace, folder, file, inputs) {
  const fileRoot = file && containingFolder(workspace.folders, file)?.uri.fsPath;
  const vars = {
    file, fileBasename: file && basename(file), fileDirname: file && dirname(file),
    fileExtname: file && extname(file), fileBasenameNoExtension: file && basename(file, extname(file)),
    fileWorkspaceFolder: fileRoot, fileWorkspaceFolderBasename: fileRoot && basename(fileRoot),
    pathSeparator: sep, '/': sep,
  };
  function variable(_, key) {
    if (inputs.has(key)) return inputs.get(key);
    if (key.startsWith('env:')) return process.env[key.slice(4)] ?? '';
    if (Object.hasOwn(vars, key) && vars[key] != null) return vars[key];
    const scoped = /^(workspaceFolder|workspaceRoot|cwd|workspaceFolderBasename|workspaceRootFolderName|relativeFile|relativeFileDirname)(?::(.+))?$/.exec(key);
    if (scoped) {
      const [, kind, name] = scoped;
      // A .code-workspace launch is deliberately unscoped. Never silently
      // substitute the first folder when a workspace variable is ambiguous.
      const root = name ? namedFolder(workspace, name) : folder?.uri.fsPath;
      if (kind === 'relativeFile' && file) return root ? relative(root, file) : file;
      if (kind === 'relativeFileDirname' && file) return root ? relative(root, dirname(file)) || '.' : dirname(file);
      if (root) return kind === 'workspaceFolderBasename' || kind === 'workspaceRootFolderName' ? basename(root) : root;
    }
    throw new Error('Unavailable debug variable ' + key);
  }
  function visit(value) {
    if (Array.isArray(value)) return value.map(visit);
    if (value && typeof value === 'object') {
      return Object.fromEntries(Object.entries(value).map(([k, v]) => {
        if (value === config && (k === 'preLaunchTask' || k === 'postDebugTask') && v === '${defaultBuildTask}') {
          return [k, v];
        }
        return [k, visit(v)];
      }));
    }
    return typeof value === 'string' ? value.replace(/\$\{([^}]+)\}/g, variable) : value;
  }
  return visit(config);
}

// Resolve the entire graph before invoking any provider, task or adapter.
// A compound can reference a unique configuration anywhere in the workspace.
// Duplicate names require a folder qualifier unless the local scope wins.
function members({ compound, folder }, options, workspace) {
  if (!Array.isArray(compound.configurations) || !compound.configurations.length ||
      (compound.stopAll !== undefined && typeof compound.stopAll !== 'boolean')) {
    throw new Error('Invalid debug compound: ' + compound.name);
  }
  const selected = new Set();
  for (const ref of compound.configurations) {
    const name = typeof ref === 'string' ? ref : ref?.name;
    if (typeof name !== 'string' || !name.trim() ||
        (typeof ref === 'object' && (typeof ref.folder !== 'string' || !ref.folder.trim()))) {
      throw new Error('Invalid configuration reference in ' + compound.name);
    }
    let matches = options.filter(item => item.config?.name === name);
    if (typeof ref === 'object') {
      const root = namedFolder(workspace, ref.folder);
      matches = matches.filter(item => item.folder?.uri.fsPath === root);
    } else {
      const local = matches.filter(item => item.folder === folder);
      if (local.length) matches = local;
    }
    if (matches.length !== 1) {
      throw new Error((matches.length ? 'Ambiguous' : 'Unknown') + ' configuration in ' + compound.name + ': ' + name);
    }
    if (selected.has(matches[0])) throw new Error('Duplicate configuration in ' + compound.name + ': ' + name);
    selected.add(matches[0]);
  }
  return [...selected];
}

export function launchPicker({ workspace, contributions, types, adapterFor, request, resolveInputs, activate, api, providers, sessions }) {
  return async ({ file, requested, folderUri, noDebug, startedByUser }, token) => {
    const uri = URI.revive(folderUri);
    const scoped = uri && workspace.folders.find(f => f.uri.toString() === uri.toString());
    if (uri && !scoped) throw new Error('Debug request is outside the workspace');
    const active = scoped ?? (file && containingFolder(workspace.folders, file)) ?? workspace.folders[0];
    const roots = scoped ? [scoped] : active ? [active, ...workspace.folders.filter(f => f !== active)] : [];
    function scopeLabel(folder) {
      if (!folder) return workspace.configuration ? 'Workspace' : '';
      if (workspace.folders.length === 1 && !workspace.configuration) return '';
      if (workspace.folders.some(other => other !== folder && other.name === folder.name)) {
        return folder.name + ' (' + folder.uri.fsPath + ')';
      }
      return folder.name;
    }
    const options = [];
    const add = ({ configurations: configs = [], inputs, compounds = [] }, folder) => {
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
    };
    if (requested && typeof requested === 'object') {
      add({ configurations: [requested] }, active);
    } else {
      for (const folder of roots) add(configurations(join(folder.uri.fsPath, '.vscode', 'launch.json')), folder);
      if (!scoped && workspace.configuration) add(configurations(workspace.configuration.fsPath, true));
    }
    if (!options.length && !requested) {
      await activate('onDebug');
      await activate('onDebugInitialConfigurations');
      for (const folder of roots.length ? roots : [undefined]) {
        for (const [handle, provider] of providers) {
          if (!provider.initial) continue;
          const provided = await api.$provideDebugConfigurations(handle, folder?.uri, token);
          add({ configurations: provided ?? [] }, folder);
        }
        for (const { initialConfigurations } of contributions) {
          if (Array.isArray(initialConfigurations)) add({ configurations: initialConfigurations }, folder);
        }
      }
    }
    const choices = options.filter(item => typeof requested !== 'string' ||
      (item.compound ?? item.config).name === requested);
    if (!choices.length) throw new Error('Add a configuration to .vscode/launch.json for your debugger extension.');
    const { ok, value } = await request({
      type: 'pick', title: 'Run and Debug', placeholder: 'Choose a trusted configuration to start',
      items: choices.map(({ config, compound, folder }, handle) => {
        const targets = compound && Array.isArray(compound.configurations)
          ? compound.configurations.map(ref => typeof ref === 'string' ? ref : ref?.folder + '/' + ref?.name) : [];
        const details = compound ? ['Compound', ...targets] : [config.type, config.request, config.program];
        return {
          label: compound?.name ?? (config.name || config.type),
          description: [scopeLabel(folder), ...details].filter(Boolean).join(' · '), handle,
        };
      }),
    }, token);
    if (!ok || !Number.isInteger(value) || !choices[value]) return;
    const choice = choices[value];
    const { compound } = choice;
    if (scoped && Array.isArray(compound?.configurations)) {
      // Explicit extension requests select within their folder. A chosen
      // compound may reference a unique target elsewhere in the workspace.
      const refs = compound.configurations;
      const outside = refs.some(ref => typeof ref === 'string' && !options.some(item => item.config?.name === ref));
      const names = new Set(refs.map(ref => ref?.folder));
      for (const folder of workspace.folders) {
        if (folder === scoped || !(outside || names.has(folder.name))) continue;
        add(configurations(join(folder.uri.fsPath, '.vscode', 'launch.json')), folder);
      }
      if (outside && workspace.configuration) add(configurations(workspace.configuration.fsPath, true));
    }
    const selected = compound ? members(choice, options, workspace) : [choice];
    for (const { config } of selected) {
      if (!types.has(config.type)) throw new Error('Load a trusted debugger extension for ' + config.type);
    }
    const launches = [];
    // Providers and interactive input prompts share a picker. Finish them
    // in declaration order before starting the adapters concurrently.
    for (const item of selected) {
      if (token.isCancellationRequested) return;
      const launch = await resolveLaunch(item);
      if (!launch) return;
      if (selected.some(other => other !== item && other.config.name === item.config.name)) {
        launch.scope = scopeLabel(item.folder);
      }
      launches.push(launch);
    }
    // Resolve provider substitutions before comparing identities, but ask
    // before any task or adapter in a compound can start. Extension and
    // adapter requests already have their own explicit launch review.
    if (startedByUser) {
      for (const { config, folderUri } of launches) {
        if (config.suppressMultipleSessionWarning === true) continue;
        const duplicate = [...sessions.values()].find(session => {
          const previous = session.dto.configuration;
          return !session.stopping && session.dto.folderUri?.toString() === folderUri?.toString() &&
            previous.name === config.name && previous.type === config.type && previous.request === config.request;
        });
        if (!duplicate) continue;
        const answer = await request({
          type: 'pick', title: duplicate.label + ' is already running',
          placeholder: 'Do you want to start another instance?',
          items: [{ label: 'Start Another Instance', handle: 0 }, { label: 'Cancel', handle: 1 }],
        }, token);
        if (!answer.ok || answer.value !== 0 || token.isCancellationRequested) return;
      }
    }
    return { launches, name: compound?.name, stopAll: compound?.stopAll, preLaunchTask: compound?.preLaunchTask, folderUri: choice.folder?.uri };

    async function resolveLaunch({ config, folder, inputs }) {
      const type = config.type;
      const name = config.name, original = JSON.stringify(config);
      // Configuration providers see Run Without Debugging before they
      // substitute variables, as does the final DAP launch or attach.
      if (noDebug === true) config.noDebug = true;
      await activate('onDebug');
      await activate('onDebugResolve');
      await activate('onDebugResolve:' + type);
      await activate('onDebugAdapterProtocolTracker');
      await activate('onDebugAdapterProtocolTracker:' + type);
      for (const [handle, provider] of providers) {
        if (provider.resolve && (provider.type === type || provider.type === '*')) {
          config = await api.$resolveDebugConfiguration(handle, folder?.uri, config, token);
          if (!config) return;
        }
      }
      const base = folder?.uri.fsPath ?? dirname(workspace.configuration.fsPath);
      // Extension-supplied configurations can also reference inputs declared
      // by the selected folder. Avoid touching launch.json for unrelated runs.
      if (inputs == null && folder && JSON.stringify(config).includes('${input:')) {
        inputs = configurations(join(base, '.vscode', 'launch.json')).inputs;
      }
      const values = new Map(), prompts = [];
      collectInputs(config, {
        kind: 'debug', definitions: inputs, values, prompts,
        aliases: contributions.find(item => item.type === type && item.variables)?.variables,
        review: () => ({
          name: config.name || type, cwd: base, source: [scopeLabel(folder), 'Debug configuration'].filter(Boolean).join(' · '),
        }),
      });
      if (!await resolveInputs(prompts, token)) return;
      config = substitute(config, workspace, folder, file, values);
      // A launch such as ${workspaceFolder}/app.js must match native breakpoint paths.
      if (process.platform === 'win32' && typeof config.program === 'string' && /^[a-z]:[\\/]/i.test(config.program)) {
        config.program = config.program.replaceAll('/', '\\');
      }
      // Resolve local working directories without changing the host process cwd.
      if (config.request === 'launch' && config.cwd === undefined) config.cwd = base;
      else if (typeof config.cwd === 'string') config.cwd = resolve(base, config.cwd);
      for (const [handle, provider] of providers) {
        if (provider.substituted && (provider.type === type || provider.type === '*')) {
          config = await api.$resolveDebugConfigurationWithSubstitutedVariables(handle, folder?.uri, config, token);
          if (!config) return;
        }
      }
      if (config.type !== type || !['launch', 'attach'].includes(config.request)) {
        throw new Error('Expected a launch or attach configuration for ' + type);
      }
      if (config.debugServer) {
        throw new Error('debugServer is unavailable in this workbench.');
      }
      const factory = adapterFor(type);
      return {
        config, folderUri: folder?.uri,
        source: { requested: name, folderUri: folder?.uri },
        /** Whether the file has another configuration with this name by now. */
        isChanged() {
          const file = folder ? join(folder.uri.fsPath, '.vscode', 'launch.json') : workspace.configuration?.fsPath;
          if (!name || !file || typeof requested === 'object') return false;
          const found = configurations(file, !folder).configurations?.find(item => item?.name === name);
          return !!found && JSON.stringify(platformOptions(found)) !== original;
        },
        validateAdapter() {
          if (!types.has(type) || adapterFor(type) !== factory) {
            throw new Error('Debug adapter changed during launch for ' + type + '. Start debugging again.');
          }
        },
      };
    }
  };
}
