import { collectInputs } from '../configuration-inputs.mjs';
import { homedir } from 'node:os';
import { dirname } from 'node:path';
import { isCancellationError } from 'vs/base/common/errors.js';
import { URI } from 'vs/base/common/uri.js';
import { say } from '../words.mjs';
import { firstFolder, namedFolder } from '../workspace.mjs';
import { folderAround } from '../tasks/computer.mjs';
import { programPaths, unresolved } from '../tasks/configuration.mjs';
import { hostTokens } from '../tasks/inputs.mjs';
import { isSame, platformOptions, targetOf, visible } from './choices.mjs';
import { Refusal } from './refusals.mjs';

// DAP startDebugging reuses the requesting adapter. Apply platform overrides
// first so they cannot silently switch the reviewed request or debugger type.
export function childConfiguration(parent, args, platform) {
  const { configuration, request } = args ?? {};
  if (!configuration || typeof configuration !== 'object' || Array.isArray(configuration) ||
      !['launch', 'attach'].includes(request)) throw new Error('Invalid child debug configuration');
  const config = platformOptions(configuration, platform);
  return { ...config, request, type: parent.type, name: config.name || parent.name };
}

/** What names a task in a configuration. */
const TASKS = ['preLaunchTask', 'postDebugTask', 'preRestartTask', 'postRestartTask'];

const inFolder = /^(workspaceFolder|workspaceRoot|cwd|workspaceFolderBasename|workspaceRootFolderName|relativeFile|relativeFileDirname)(?::(.+))?$/;

/** The variables that only the extension host can tell, such as those of settings and of the selection. The one of another computer tells all. */
function asked(config, isThere) {
  const texts = [];
  (function visit(value) {
    if (typeof value === 'string') texts.push(value);
    else if (value && typeof value === 'object') Object.values(value).forEach(visit);
  })(config);
  if (isThere) return hostTokens(texts, true).filter(token => token !== '${defaultBuildTask}');
  return hostTokens(texts).filter(token => !inFolder.test(token.slice(2, -1)) && !/^\$\{file/.test(token));
}

function substitute(config, workspace, folder, file, inputs, computer) {
  const { basename, dirname, extname, relative, sep } = computer.paths;
  const around = !computer.far && file && folderAround(workspace, file, computer), fileRoot = around && computer.path(around.uri);
  const vars = {
    file, fileBasename: file && basename(file), fileDirname: file && dirname(file),
    fileExtname: file && extname(file), fileBasenameNoExtension: file && basename(file, extname(file)),
    fileWorkspaceFolder: fileRoot, fileWorkspaceFolderBasename: fileRoot && basename(fileRoot),
    fileDirnameBasename: file && basename(dirname(file)),
    pathSeparator: sep, '/': sep, userHome: homedir(), ...programPaths,
  };
  function variable(_, key) {
    if (inputs.has(key)) return inputs.get(key);
    // What this computer would say is wrong over there.
    if (computer.far) return unresolved(key, file, workspace.folders.length > 1);
    if (key.startsWith('env:')) return process.env[key.slice(4)] ?? '';
    if (Object.hasOwn(vars, key) && vars[key] != null) return vars[key];
    const scoped = inFolder.exec(key);
    if (scoped) {
      const [, kind, name] = scoped;
      // A .code-workspace launch is deliberately unscoped. Never silently
      // substitute the first folder when a workspace variable is ambiguous.
      const root = name ? namedFolder(workspace, name, computer.path) : folder && computer.path(folder.uri);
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
        if (value === config && TASKS.includes(k) && v === '${defaultBuildTask}') {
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
        throw new Error(say`Can not find folder with name '${ref.folder}' for configuration '${name}' in compound '${compound.name}'.`);
      }
    }
    const local = matches.filter(item => item.folder === folder && item.isUser === isUser);
    if (matches.length > 1 && local.length) matches = local;
    if (!matches.length) throw new Error(say`Could not find launch configuration '${name}' in the workspace.`);
    if (matches.length > 1) {
      throw new Error(say`There are multiple launch configurations '${name}' in the workspace. Use folder name to qualify the configuration.`);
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
  if (!type) return say("Missing property 'type' for the chosen launch configuration.");
  if (!types.has(type)) return say`Configured debug type '${type}' is not supported.`;
}

export function launchPicker({ workspace, computer, contributions, types, isOn, adapterFor, request, resolveInputs, resolveVariables, activate, api, providers, sessions, choices, chosen, language, correct }) {
  const { scopeLabel, options: optionsOf } = choices;

  /** The debugger for the open file that can start without a configuration. With several of them the user chooses, and `null` means none. */
  async function guess(token) {
    const known = contributions.filter(item => isOn(item) && item.languages?.includes(language()));
    for (const { type } of known) await activate('onDebugResolve:' + type);
    const found = known.filter(item => [...providers.values()].some(({ resolve, type }) => resolve && type === item.type));
    if (found.length < 2) return found.length === known.length ? found[0]?.type : undefined;
    const items = found.map(({ label, type }, handle) => ({ label: label || type, handle }));
    const answer = await request({ type: 'pick', title: say('Select debugger'), items }, token);
    return answer.ok ? found[answer.value]?.type ?? null : null;
  }

  return async ({ file: key, requested, folderUri, noDebug, startedByUser, wanted, fills, browses, query }, token) => {
    // Its extension host says which system it has.
    if (computer.far) await activate('onDebug');
    const file = computer.fileOf(key), uri = URI.revive(folderUri);
    const scoped = uri && workspace.folders.find(f => f.uri.toString() === uri.toString());
    if (uri && !scoped) throw new Error('Debug request is outside the workspace');
    const active = scoped ?? (file && folderAround(workspace, file, computer)) ?? workspace.folders[0];
    const roots = scoped ? [scoped] : active ? [active, ...workspace.folders.filter(f => f !== active)] : [];
    // A command can leave out what the chosen configuration has.
    const around = fills ? await choices.latest() : undefined;
    const options = around?.config ? [{ ...around, config: { ...structuredClone(around.config), ...requested } }]
      : requested && typeof requested === 'object' ? optionsOf({ configurations: [requested] }, active)
      : await choices.fromFiles(roots, !!scoped);
    let guessed;
    if (!options.length && !requested) {
      await activate('onDebug');
      guessed = browses || !language() ? undefined : await guess(token);
      if (guessed === null) return;
    }
    if (!options.length && !requested && !guessed) {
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
    if (!shown.length && !browses && !guessed) throw new Error('Add a configuration to .vscode/launch.json for your debugger extension.');
    const choice = guessed ? { config: {}, folder: active, guessed }
      : (browses ? undefined : await following(shown)) ?? await choices.choose(shown, { browses, query, placeholder: say('Type the name of a launch configuration to run.') }, token);
    if (!choice) return;
    if (startedByUser && !requested && !guessed && !choice.isDynamic) await chosen(targetOf(choice));
    const { compound } = choice;
    if (scoped && Array.isArray(compound?.configurations)) {
      // Explicit extension requests select within their folder. A chosen
      // compound may reference a unique target elsewhere in the workspace.
      const refs = compound.configurations;
      const outside = refs.some(ref => typeof ref === 'string' && !options.some(item => item.config?.name === ref));
      const names = new Set(refs.map(ref => ref?.folder));
      for (const folder of workspace.folders) {
        if (folder === scoped || !(outside || names.has(folder.name))) continue;
        options.push(...await choices.fromFiles([folder], true));
      }
      if (outside) options.push(...await choices.shared());
    }
    const selected = compound ? members(choice, options) : [choice];
    if (!selected.length) return;
    // Other extension hosts may still be starting.
    if (selected.some(({ config }) => !types.has(config.type))) await activate('onDebug');
    for (const { config } of guessed ? [] : selected) {
      if (!config.type || typeof config.type !== 'string') throw new Refusal(problemOf({ ...config, type: undefined }, types));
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
    // before any task or adapter in a compound can start. An extension or
    // an adapter knows by itself how many programs it wants.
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
          items: [{ label: 'Start Another Instance', handle: 0 }, { label: say('Cancel'), handle: 1 }],
        }, token);
        if (!answer.ok || answer.value !== 0 || token.isCancellationRequested) return;
      }
    }
    return { launches, name: compound?.name, stopAll: compound?.stopAll, preLaunchTask: compound?.preLaunchTask, folderUri: choice.folder?.uri };

    /** What starts without a question: the one that somebody has named, or the one in the title of Run and Debug. */
    async function following(shown) {
      if (requested) return shown.length === 1 ? shown[0] : undefined;
      const next = shown.find(item => isSame(item, wanted));
      if (next) return next;
      const latest = await choices.latest();
      return latest && shown.find(item => isSame(item, targetOf(latest)));
    }

    async function resolveLaunch({ config, folder, inputs, isDynamic, isUser, guessed }) {
      let { type = guessed } = config;
      const { name } = config, original = JSON.stringify(config);
      const isListed = !!name && !isDynamic && typeof requested !== 'object';
      // An extension that gives `null` wants the user to look at the file. One
      // that gives nothing has said everything itself.
      const fix = answer => {
        if (answer === null && folder && !isUser && !token.isCancellationRequested) correct(folder, name, type);
      };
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
            if (!config) return type && fix(config);
          }
        }
        if (!config.type) return;
      }
      await activate('onDebugAdapterProtocolTracker');
      await activate('onDebugAdapterProtocolTracker:' + type);
      // Without a folder over there the debugger chooses a place.
      // Nothing can start in a folder of an extension.
      const base = computer.provided ? undefined : computer.far ? folder && computer.path(folder.uri) : folder?.uri.fsPath ?? (workspace.configuration ? dirname(workspace.configuration.fsPath) : homedir());
      // Extension-supplied configurations can also reference inputs declared
      // by the selected folder. Avoid touching launch.json for unrelated runs.
      if (inputs == null && folder && JSON.stringify(config).includes('${input:')) {
        ({ inputs } = await choices.again({ folder }));
      }
      config = await fill(config).catch(error => {
        if (!isCancellationError(error)) throw new Refusal(error.message, { isListed });
      });
      if (!config) return;
      // A launch such as ${workspaceFolder}/app.js must match native breakpoint paths.
      if (computer.platform === 'win32' && typeof config.program === 'string' && /^[a-z]:[\\/]/i.test(config.program)) {
        config.program = config.program.replaceAll('/', '\\');
      }
      // Resolve local working directories without changing the host process cwd.
      if (config.request === 'launch' && config.cwd === undefined) config.cwd = base;
      else if (typeof config.cwd === 'string' && !computer.provided) config.cwd = computer.paths.resolve(base ?? '/', config.cwd);
      const { request: asks } = config;
      for (const wanted of [type, '*']) {
        for (const [handle, provider] of providers) {
          if (!provider.substituted || provider.type !== wanted) continue;
          config = await api.$resolveDebugConfigurationWithSubstitutedVariables(handle, folder?.uri, config, token).catch(error => {
            if (!isCancellationError(error)) throw new Refusal(error.message, { after: () => fix(null) });
          });
          if (!config) return fix(config);
        }
      }
      type = config.type;
      const problem = problemOf({ type, request: asks }, types);
      if (problem) throw new Refusal(problem, { missing: type && !types.has(type) ? type : undefined });
      const known = contributions.find(item => item.type === type);
      if (known && !isOn(known)) throw new Refusal(say`Configured debug type '${type}' is installed but not supported in this environment.`);
      // Somebody who writes a debugger can start its adapter alone. It waits at a port.
      const adapter = () => typeof config.debugServer === 'number' ? undefined : adapterFor(type);
      const factory = adapter();
      return {
        config, folderUri: folder?.uri,
        source: { requested: guessed ? structuredClone(config) : name, folderUri: folder?.uri },
        /** Whether the file has another configuration with this name by now. */
        async isChanged() {
          if (!name || !(folder || workspace.configuration || isUser) || isDynamic || typeof requested === 'object') return false;
          const { configurations: items } = await choices.again({ folder, isUser });
          const found = items.find(item => item.name === name);
          return !!found && JSON.stringify(platformOptions(found, computer.platform)) !== original;
        },
        validateAdapter() {
          if (!types.has(type) || adapter() !== factory) {
            throw new Refusal('Debug adapter changed during launch for ' + type + '. Start debugging again.');
          }
        },
      };

      /** Give the variables their values. The user can cancel that. */
      async function fill(config) {
        const values = new Map(), prompts = [];
        collectInputs(config, {
          kind: 'debug', definitions: inputs, values, prompts,
          aliases: contributions.find(item => item.type === type && item.variables)?.variables,
          review: () => ({
            name: config.name || type, cwd: base ?? '', source: [scopeLabel(folder, isUser), 'Debug configuration'].filter(Boolean).join(' · '),
          }),
        });
        // A picker can take the focus, so the selection counts from before.
        const tokens = asked(config, computer.far);
        if (tokens.length) {
          const found = await resolveVariables(folder?.uri ?? firstFolder(workspace), tokens);
          for (const [key, value] of found) values.set(key, value);
        }
        if (await resolveInputs(prompts, token)) return substitute(config, workspace, folder, file, values, computer);
      }
    }
  };
}
