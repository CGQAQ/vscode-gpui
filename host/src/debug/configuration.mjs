import { collectInputs } from '../configuration-inputs.mjs';
import { homedir } from 'node:os';
import { basename, dirname, extname, relative, resolve, sep } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { containingFolder, firstFolder, namedFolder } from '../workspace.mjs';
import { programPaths, unresolved } from '../tasks/configuration.mjs';
import { hostTokens } from '../tasks/inputs.mjs';
import { configurations, isSame, launchPath, launchSection, optionsOf, platformOptions, targetOf, visible } from './choices.mjs';

// DAP startDebugging reuses the requesting adapter. Apply platform overrides
// first so they cannot silently switch the reviewed request or debugger type.
export function childConfiguration(parent, args) {
  const { configuration, request } = args ?? {};
  if (!configuration || typeof configuration !== 'object' || Array.isArray(configuration) ||
      !['launch', 'attach'].includes(request)) throw new Error('Invalid child debug configuration');
  const config = platformOptions(configuration);
  return { ...config, request, type: parent.type, name: config.name || parent.name };
}

const inFolder = /^(workspaceFolder|workspaceRoot|cwd|workspaceFolderBasename|workspaceRootFolderName|relativeFile|relativeFileDirname)(?::(.+))?$/;

/** The variables that only the extension host can tell, such as those of settings and of the selection. */
function asked(config) {
  const texts = [];
  (function visit(value) {
    if (typeof value === 'string') texts.push(value);
    else if (value && typeof value === 'object') Object.values(value).forEach(visit);
  })(config);
  return hostTokens(texts).filter(token => !inFolder.test(token.slice(2, -1)) && !/^\$\{file/.test(token));
}

function substitute(config, workspace, folder, file, inputs) {
  const fileRoot = file && containingFolder(workspace.folders, file)?.uri.fsPath;
  const vars = {
    file, fileBasename: file && basename(file), fileDirname: file && dirname(file),
    fileExtname: file && extname(file), fileBasenameNoExtension: file && basename(file, extname(file)),
    fileWorkspaceFolder: fileRoot, fileWorkspaceFolderBasename: fileRoot && basename(fileRoot),
    fileDirnameBasename: file && basename(dirname(file)),
    pathSeparator: sep, '/': sep, userHome: homedir(), ...programPaths,
  };
  function variable(_, key) {
    if (inputs.has(key)) return inputs.get(key);
    if (key.startsWith('env:')) return process.env[key.slice(4)] ?? '';
    if (Object.hasOwn(vars, key) && vars[key] != null) return vars[key];
    const scoped = inFolder.exec(key);
    if (scoped) {
      const [, kind, name] = scoped;
      // A .code-workspace launch is deliberately unscoped. Never silently
      // substitute the first folder when a workspace variable is ambiguous.
      const root = name ? namedFolder(workspace, name) : folder?.uri.fsPath;
      if (kind === 'relativeFile' && file) return root ? relative(root, file) : file;
      if (kind === 'relativeFileDirname' && file) return root ? relative(root, dirname(file)) || '.' : dirname(file);
      if (root) return kind === 'workspaceFolderBasename' || kind === 'workspaceRootFolderName' ? basename(root) : root;
    }
    return unresolved(key, file, workspace.folders.length > 1);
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
function members({ compound, folder, isUser }, options) {
  const selected = [];
  for (const ref of compound.configurations) {
    const name = typeof ref === 'string' ? ref : ref?.name;
    // A compound that has its own name in the list doesn't start itself.
    if (name === compound.name) continue;
    let matches = options.filter(item => item.config && item.config.name === name);
    if (ref?.folder) {
      matches = matches.filter(item => item.folder?.name === ref.folder);
      if (matches.length !== 1) {
        throw new Error(`Can not find folder with name '${ref.folder}' for configuration '${name}' in compound '${compound.name}'.`);
      }
    }
    const local = matches.filter(item => item.folder === folder && item.isUser === isUser);
    if (matches.length > 1 && local.length) matches = local;
    if (!matches.length) throw new Error(`Could not find launch configuration '${name}' in the workspace.`);
    if (matches.length > 1) {
      throw new Error(`There are multiple launch configurations '${name}' in the workspace. Use folder name to qualify the configuration.`);
    }
    selected.push(matches[0]);
  }
  return selected;
}

/** Why a configuration cannot start, in the words of Code - OSS. */
function problemOf({ type, request }, types) {
  if (request !== 'launch' && request !== 'attach') {
    return request ? `Attribute 'request' has an unsupported value '${request}' in the chosen debug configuration.`
      : "Attribute 'request' is missing from the chosen debug configuration.";
  }
  if (!type) return "Missing property 'type' for the chosen launch configuration.";
  if (!types.has(type)) return `Configured debug type '${type}' is not supported.`;
}

export function launchPicker({ workspace, configuration, contributions, types, adapterFor, request, resolveInputs, resolveVariables, activate, api, providers, sessions, choices, chosen }) {
  const { scopeLabel } = choices;
  return async ({ file, requested, folderUri, noDebug, startedByUser, wanted, browses, query }, token) => {
    const uri = URI.revive(folderUri);
    const scoped = uri && workspace.folders.find(f => f.uri.toString() === uri.toString());
    if (uri && !scoped) throw new Error('Debug request is outside the workspace');
    const active = scoped ?? (file && containingFolder(workspace.folders, file)) ?? workspace.folders[0];
    const roots = scoped ? [scoped] : active ? [active, ...workspace.folders.filter(f => f !== active)] : [];
    const options = requested && typeof requested === 'object' ? optionsOf({ configurations: [requested] }, active)
      : choices.fromFiles(roots, !!scoped);
    if (!options.length && !requested) {
      await activate('onDebug');
      await activate('onDebugInitialConfigurations');
      for (const folder of roots.length ? roots : [undefined]) {
        for (const [handle, provider] of providers) {
          if (!provider.initial) continue;
          const provided = await api.$provideDebugConfigurations(handle, folder?.uri, token);
          options.push(...optionsOf({ configurations: provided ?? [] }, folder));
        }
        for (const { initialConfigurations } of contributions) {
          if (Array.isArray(initialConfigurations)) options.push(...optionsOf({ configurations: initialConfigurations }, folder));
        }
      }
    }
    const shown = requested ? options.filter(item => typeof requested !== 'string' || (item.compound ?? item.config).name === requested)
      : visible(options);
    if (!shown.length && !browses) throw new Error('Add a configuration to .vscode/launch.json for your debugger extension.');
    // The user started this one by its name, so there is nothing to ask.
    const choice = shown.find(item => isSame(item, wanted)) ?? await choices.choose(shown, {
      browses, query, placeholder: 'Choose a trusted configuration to start' }, token);
    if (!choice) return;
    if (startedByUser && !requested && !choice.isDynamic) chosen(targetOf(choice));
    const { compound } = choice;
    if (scoped && Array.isArray(compound?.configurations)) {
      // Explicit extension requests select within their folder. A chosen
      // compound may reference a unique target elsewhere in the workspace.
      const refs = compound.configurations;
      const outside = refs.some(ref => typeof ref === 'string' && !options.some(item => item.config?.name === ref));
      const names = new Set(refs.map(ref => ref?.folder));
      for (const folder of workspace.folders) {
        if (folder === scoped || !(outside || names.has(folder.name))) continue;
        options.push(...optionsOf(configurations(launchPath(folder)), folder));
      }
      if (outside) options.push(...choices.shared());
    }
    const selected = compound ? members(choice, options) : [choice];
    if (!selected.length) return;
    // Other extension hosts may still be starting.
    if (selected.some(({ config }) => !types.has(config.type))) await activate('onDebug');
    for (const { config } of selected) {
      if (!config.type || typeof config.type !== 'string') throw new Error(problemOf({ ...config, type: undefined }, types));
    }
    const launches = [];
    // Providers and interactive input prompts share a picker. Finish them
    // in declaration order before starting the adapters concurrently.
    for (const item of selected) {
      if (token.isCancellationRequested) return;
      const launch = await resolveLaunch(item);
      if (!launch) return;
      if (selected.some(other => other !== item && other.config.name === item.config.name)) {
        launch.scope = scopeLabel(item.folder, item.isUser);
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

    async function resolveLaunch({ config, folder, inputs, isDynamic, isUser }) {
      let { type } = config;
      const name = config.name, original = JSON.stringify(config);
      // Configuration providers see Run Without Debugging before they
      // substitute variables, as does the final DAP launch or attach.
      if (noDebug === true) config.noDebug = true;
      await activate('onDebug');
      await activate('onDebugResolve');
      // Those of the type come first. They can change it, and then the others of the new type follow.
      for (const seen = new Set(); !seen.has(type); type = config.type) {
        seen.add(type);
        await activate('onDebugResolve:' + type);
        for (const wanted of [type, '*']) {
          for (const [handle, provider] of providers) {
            if (!provider.resolve || provider.type !== wanted) continue;
            config = await api.$resolveDebugConfiguration(handle, folder?.uri, config, token);
            if (!config) return;
          }
        }
        if (!config.type) return;
      }
      await activate('onDebugAdapterProtocolTracker');
      await activate('onDebugAdapterProtocolTracker:' + type);
      const base = folder?.uri.fsPath ?? (workspace.configuration ? dirname(workspace.configuration.fsPath) : homedir());
      // Extension-supplied configurations can also reference inputs declared
      // by the selected folder. Avoid touching launch.json for unrelated runs.
      if (inputs == null && folder && JSON.stringify(config).includes('${input:')) {
        inputs = configurations(launchPath(folder)).inputs;
      }
      const values = new Map(), prompts = [];
      collectInputs(config, {
        kind: 'debug', definitions: inputs, values, prompts,
        aliases: contributions.find(item => item.type === type && item.variables)?.variables,
        review: () => ({
          name: config.name || type, cwd: base, source: [scopeLabel(folder, isUser), 'Debug configuration'].filter(Boolean).join(' · '),
        }),
      });
      // A picker can take the focus, so the selection counts from before.
      const tokens = asked(config);
      if (tokens.length) {
        const found = await resolveVariables(folder?.uri ?? firstFolder(workspace), tokens);
        for (const [key, value] of found) values.set(key, value);
      }
      if (!await resolveInputs(prompts, token)) return;
      config = substitute(config, workspace, folder, file, values);
      // A launch such as ${workspaceFolder}/app.js must match native breakpoint paths.
      if (process.platform === 'win32' && typeof config.program === 'string' && /^[a-z]:[\\/]/i.test(config.program)) {
        config.program = config.program.replaceAll('/', '\\');
      }
      // Resolve local working directories without changing the host process cwd.
      if (config.request === 'launch' && config.cwd === undefined) config.cwd = base;
      else if (typeof config.cwd === 'string') config.cwd = resolve(base, config.cwd);
      const { request: asks } = config;
      for (const wanted of [type, '*']) {
        for (const [handle, provider] of providers) {
          if (!provider.substituted || provider.type !== wanted) continue;
          config = await api.$resolveDebugConfigurationWithSubstitutedVariables(handle, folder?.uri, config, token);
          if (!config) return;
        }
      }
      type = config.type;
      const problem = problemOf({ type, request: asks }, types);
      if (problem) throw new Error(problem);
      if (config.debugServer) {
        throw new Error('debugServer is unavailable in this workbench.');
      }
      const factory = adapterFor(type);
      return {
        config, folderUri: folder?.uri,
        source: { requested: name, folderUri: folder?.uri },
        /** Whether the file has another configuration with this name by now. */
        isChanged() {
          const file = folder ? launchPath(folder) : workspace.configuration?.fsPath;
          if (!name || !(file || isUser) || isDynamic || typeof requested === 'object') return false;
          const { configurations: items } = isUser ? launchSection(configuration.userLocal.getValue('launch')) : configurations(file, !folder);
          const found = items.find(item => item.name === name);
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
