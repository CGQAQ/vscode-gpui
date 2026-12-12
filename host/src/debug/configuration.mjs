import { existsSync, readFileSync } from 'node:fs';
import { basename, dirname, extname, join, relative, sep } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { URI } from 'vs/base/common/uri.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';

// Only read workspace settings on an explicit request to start debugging.
// Never run tasks, commands, or input resolvers embedded in a launch file.
function configurations(workspace) {
  const file = join(workspace, '.vscode', 'launch.json');
  if (!existsSync(file)) return [];
  const errors = [];
  const value = parse(readFileSync(file, 'utf8').replace(/^\uFEFF/, ''), errors, { allowTrailingComma: true });
  if (errors.length || !Array.isArray(value?.configurations)) throw new Error('Invalid .vscode/launch.json');
  return value.configurations;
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

function substitute(value, workspace, file) {
  if (Array.isArray(value)) return value.map(item => substitute(item, workspace, file));
  if (value && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, substitute(v, workspace, file)]));
  }
  if (typeof value !== 'string') return value;
  const vars = {
    workspaceFolder: workspace, workspaceRoot: workspace, workspaceFolderBasename: basename(workspace),
    file, relativeFile: file && relative(workspace, file), fileBasename: file && basename(file),
    fileDirname: file && dirname(file), fileExtname: file && extname(file), pathSeparator: sep,
    fileBasenameNoExtension: file && basename(file, extname(file)),
  };
  return value.replace(/\$\{([^}]+)\}/g, (_, key) => {
    if (!Object.hasOwn(vars, key) || vars[key] == null) throw new Error('Unavailable debug variable ' + key);
    return vars[key];
  });
}

export function launchPicker({ workspace, contributions, request, activate, api, providers }) {
  const folder = URI.file(workspace);
  const types = new Set(contributions.map(item => item.type));
  return async ({ file, requested }) => {
    const explicit = requested && typeof requested === 'object';
    const options = (explicit ? [requested] : configurations(workspace)
      .filter(config => !requested || config?.name === requested)).map(platformOptions);
    if (!options.length && !requested) {
      await activate('onDebug');
      await activate('onDebugInitialConfigurations');
      for (const [handle, provider] of providers) {
        if (!provider.initial) continue;
        const provided = await api.$provideDebugConfigurations(handle, folder, CancellationToken.None);
        options.push(...provided.map(platformOptions));
      }
      for (const { initialConfigurations } of contributions) {
        if (Array.isArray(initialConfigurations)) options.push(...initialConfigurations.map(platformOptions));
      }
    }
    if (options.some(c => !c || typeof c.type !== 'string' || !c.type ||
        (c.name !== undefined && typeof c.name !== 'string'))) throw new Error('Invalid debug configuration');
    if (!options.length) throw new Error('Add a configuration to .vscode/launch.json for your debugger extension.');
    const { ok, value } = await request({
      type: 'pick', title: 'Run and Debug', placeholder: 'Choose a trusted configuration to start',
      items: options.map(({ name, type, request, program }, handle) => ({
        label: name || type, description: [type, request, program].filter(Boolean).join(' · '), handle,
      })),
    });
    if (!ok || !Number.isInteger(value) || !options[value]) return;
    let config = options[value];
    const type = config.type;
    if (!types.has(type)) throw new Error('Load a trusted debugger extension for ' + type);
    await activate('onDebug');
    await activate('onDebugResolve');
    await activate('onDebugResolve:' + type);
    await activate('onDebugAdapterProtocolTracker');
    await activate('onDebugAdapterProtocolTracker:' + type);
    for (const [handle, provider] of providers) {
      if (provider.resolve && (provider.type === type || provider.type === '*')) {
        config = await api.$resolveDebugConfiguration(handle, folder, config, CancellationToken.None);
        if (!config) return;
      }
    }
    config = substitute(config, workspace, file);
    for (const [handle, provider] of providers) {
      if (provider.substituted && (provider.type === type || provider.type === '*')) {
        config = await api.$resolveDebugConfigurationWithSubstitutedVariables(handle, folder, config, CancellationToken.None);
        if (!config) return;
      }
    }
    if (config.type !== type || !['launch', 'attach'].includes(config.request)) {
      throw new Error('Expected a launch or attach configuration for ' + type);
    }
    if (config.preLaunchTask || config.postDebugTask || config.debugServer || config.compound) {
      throw new Error('Debug tasks, debugServer and compounds are unavailable in this workbench.');
    }
    return config;
  };
}
