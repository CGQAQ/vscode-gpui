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
  if (!Array.isArray(launch?.configurations)) throw new Error('Invalid launch configurations in ' + file);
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

export function launchPicker({ workspace, contributions, request, resolveInputs, activate, api, providers }) {
  const types = new Set(contributions.map(item => item.type));
  return async ({ file, requested, folderUri }, token) => {
    const uri = URI.revive(folderUri);
    const scoped = uri && workspace.folders.find(f => f.uri.toString() === uri.toString());
    if (uri && !scoped) throw new Error('Debug request is outside the workspace');
    const active = scoped ?? (file && containingFolder(workspace.folders, file)) ?? workspace.folders[0];
    const roots = scoped ? [scoped] : [active, ...workspace.folders.filter(f => f !== active)];
    function scopeLabel(folder) {
      if (!folder) return 'Workspace';
      if (workspace.folders.length === 1 && !workspace.configuration) return '';
      if (workspace.folders.some(other => other !== folder && other.name === folder.name)) {
        return folder.name + ' (' + folder.uri.fsPath + ')';
      }
      return folder.name;
    }
    const options = [];
    const add = ({ configurations: configs = [], inputs }, folder) => {
      for (const candidate of configs) {
        const config = platformOptions(candidate);
        if (typeof requested === 'string' && config.name !== requested) continue;
        if (!config.type || typeof config.type !== 'string' ||
            (config.name !== undefined && typeof config.name !== 'string')) throw new Error('Invalid debug configuration');
        options.push({ config, folder, inputs });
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
      for (const folder of roots) {
        for (const [handle, provider] of providers) {
          if (!provider.initial) continue;
          const provided = await api.$provideDebugConfigurations(handle, folder.uri, token);
          add({ configurations: provided ?? [] }, folder);
        }
        for (const { initialConfigurations } of contributions) {
          if (Array.isArray(initialConfigurations)) add({ configurations: initialConfigurations }, folder);
        }
      }
    }
    if (!options.length) throw new Error('Add a configuration to .vscode/launch.json for your debugger extension.');
    const { ok, value } = await request({
      type: 'pick', title: 'Run and Debug', placeholder: 'Choose a trusted configuration to start',
      items: options.map(({ config: { name, type, request, program }, folder }, handle) => ({
        label: name || type,
        description: [scopeLabel(folder), type, request, program].filter(Boolean).join(' · '), handle,
      })),
    }, token);
    if (!ok || !Number.isInteger(value) || !options[value]) return;
    let { config, folder, inputs } = options[value];
    const type = config.type;
    if (!types.has(type)) throw new Error('Load a trusted debugger extension for ' + type);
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
    if (config.debugServer || config.compound) {
      throw new Error('debugServer and compounds are unavailable in this workbench.');
    }
    return { config, folderUri: folder?.uri };
  };
}
