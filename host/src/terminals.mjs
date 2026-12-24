import { completeCustomTerminal, createTaskTerminals } from './tasks/terminals.mjs';
import { targetColumn } from './tabs.mjs';
import { TerminalExitReason as Reason, TerminalLocation } from 'vs/platform/terminal/common/terminal.js';
import { MergedEnvironmentVariableCollection } from 'vs/platform/terminal/common/environmentVariableCollection.js';
import { basename, resolve } from 'node:path';
import { StringDecoder } from 'node:string_decoder';
import { createTerminalCompletions } from './terminal-completions.mjs';
import { createTerminalEnvironment } from './terminal-environment.mjs';
import { createTerminalFixes } from './terminal-fixes.mjs';
import { shellIntegration } from './terminal-shell.mjs';
import { filePath } from './documents.mjs';
import { containingFolder, firstFolder, namedFolder } from './workspace.mjs';

function workingDirectory(workspace, config, activeFile) {
  const { cwd, location } = config;
  // A file URI already identifies a literal path, even if its filename
  // contains characters that look like a workspace variable.
  if (cwd && typeof cwd === 'object') return filePath(cwd);
  const active = activeFile && containingFolder(workspace.folders, activeFile);
  const chosen = location?.gpuiFolder && workspace.folders.find(folder => folder.uri.fsPath === location.gpuiFolder);
  if (location?.gpuiFolder && !chosen) throw new Error('The selected workspace folder was removed');
  const base = ((chosen || active)?.uri ?? firstFolder(workspace)).fsPath;
  if (!cwd) return base;
  const expanded = cwd.replace(/\$\{(workspaceFolder|workspaceFolderBasename|workspaceRoot)(?::([^}]+))?}/g,
    (_, key, name) => {
      const path = name ? namedFolder(workspace, name) : base;
      return key === 'workspaceFolderBasename' ? basename(path) : path;
    });
  return resolve(base, expanded);
}

// Code - OSS allocates a temporary UUID before its terminal-open notification.
// Accept both IDs so immediate calls to show(), sendText() and dispose() work.
export function createTerminals({ menus, configuration, ext, send, dispatch, workspace, activeFile, report, activate, request, extensions, taskTerminals, execute, log }) {
  const api = ext.ExtHostTerminalService;
  const entries = new Map();
  const collections = new Map();
  const profileProviders = new Map();
  const profiles = [];
  for (const { contributes, identifier } of extensions) {
    const items = contributes?.terminal?.profiles;
    if (!Array.isArray(items)) continue;
    for (const profile of items) {
      if (typeof profile?.id === 'string' && profile.id && typeof profile.title === 'string') {
        profiles.push({ id: profile.id, label: profile.title, owner: identifier.value });
      }
    }
  }
  const environment = createTerminalEnvironment({ collections, workspace, extensions, send });
  let sequence = 0;
  let active;
  let linkProvider = false;
  const listeners = {};
  const emit = (term, op, data = {}) => send({ type: 'terminal', event: { id: term.id, op, ...data } });

  const own = (id, op, data) => send({ type: 'terminal', event: { id, own: true, op, ...data } });
  const completions = createTerminalCompletions({ api, emit, own, entries, activate, configuration, log,
    active: term => active === term && !term.closed });
  const fixes = createTerminalFixes({ api, extensions, activate, execute, request, dispatch, emit, log,
    active: term => active === term && !term.closed });

  function allocate(alias, name, custom, task) {
    const term = { id: ++sequence, alias, name, custom, task, pending: [] };
    entries.set(term.id, term);
    if (alias) entries.set(alias, term);
    return term;
  }

  // Code - OSS checks the proposed APIs and subscribes on the first listener.
  // Never request data from private workbench terminals or retain a backlog.
  function setDataEvents(enabled) {
    if (!!listeners.data === enabled) return;
    listeners.data = enabled ? (id, text) => api.$acceptTerminalProcessData(id, text) : undefined;
    for (const [id, term] of entries) {
      if (id !== term.id || term.custom || term.finished) continue;
      term.decoder = undefined;
      // Tasks and integrated shells already require the native output stream.
      if (term.opened && !term.task && !term.integration) emit(term, 'dataEvents', { enabled });
    }
  }

  function finishData(term) {
    const tail = term.decoder?.end();
    term.decoder = undefined;
    if (tail) return listeners.data?.(term.id, tail);
  }

  async function select(term) {
    if (active === term) return;
    fixes.dismiss(active);
    completions.cancel(active);
    active = term;
    await api.$acceptActiveTerminalChanged(term?.id ?? null);
  }

  async function close(term, reason, code) {
    if (!term || term.closed) return;
    // Cancelling a desktop task is asynchronous. Keep its entry until
    // the workbench has reaped the child, even for a user-closed tab.
    if (term.desktopTask && term.opened && !term.custom && !term.finished && reason !== Reason.Process) {
      if (term.stopping === undefined) {
        term.stopping = reason;
        emit(term, 'stopTask');
      }
      return;
    }
    term.closed = true;
    fixes.clear(term);
    term.onClose?.();
    entries.delete(term.id);
    entries.delete(term.alias);
    try {
      await finishData(term);
      await term.integration?.close(code);
      if (active === term) await select(undefined);
      if (term.custom && !term.finished && !term.completing && reason !== Reason.Process) await api.$acceptProcessShutdown(term.id, true);
    } catch (error) { report(error); }
    if (!term.task || term.desktopTask && term.opened) emit(term, 'close');
    try { await api.$acceptTerminalClosed(term.id, code, reason); }
    finally { await term.finish?.(code, reason !== Reason.Process); }
  }

  async function start(term) {
    if (term.closed || term.finished || term.completing) return;
    const dimensions = term.dimensions ?? { columns: 80, rows: 24 };
    const error = await api.$startExtensionTerminal(term.id, dimensions);
    if (error) throw new Error(error.message);
    if (term.closed || term.finished || term.completing) return;
    term.started = true;
    for (const text of term.pending.splice(0)) await api.$acceptProcessInput(term.id, text);
  }

  function input(term, text) {
    if (!term || term.closed || term.finished) return;
    fixes.clear(term);
    completions.cancel(term);
    if (term.desktopTask && !term.opened) term.pending.push(text);
    else if (!term.custom) emit(term, 'input', { text });
    else if (term.started) return api.$acceptProcessInput(term.id, text);
    else term.pending.push(text);
  }

  async function lookup(id) {
    const term = entries.get(id);
    // An extension can call show/sendText in the same turn as createTerminal.
    if (term?.preparing) await term.preparing;
    return term;
  }

  async function open(alias, config) {
    const name = config.name || 'Terminal';
    const custom = !!config.isExtensionCustomPtyTerminal;
    let cwd;
    try { cwd = workingDirectory(workspace, config, activeFile()); }
    catch (error) {
      // createTerminal already returned an object to the extension. Complete
      // its lifecycle without starting a process in an unintended directory.
      const id = ++sequence;
      await api.$acceptTerminalOpened(id, alias, name, { name });
      await api.$acceptTerminalClosed(id, 1, Reason.Process);
      send({ type: 'message', level: 'warn', text: error.message });
      return;
    }
    // Code - OSS can send the parent's temporary UUID or the assigned numeric ID.
    // Capture it before allocating the child, even for back-to-back creates.
    const parent = config.location?.splitActiveTerminal ? active : entries.get(config.location?.parentTerminal);
    const term = allocate(alias, name, custom, false);
    const env = Object.assign(Object.create(null), config.env);
    // Inherit only the values affected by a collection. Never mutate the host
    // environment or send its unrelated variables over the workbench pipe.
    let ready;
    if (!custom && !config.strictEnv && collections.size) {
      const folder = containingFolder(workspace.folders, cwd);
      const scope = folder && { workspaceFolder: folder };
      const merged = new MergedEnvironmentVariableCollection(collections);
      const inherited = Object.create(null);
      for (const key of merged.getVariableMap(scope).keys()) {
        inherited[key] = Object.hasOwn(env, key) ? env[key] : process.env[key];
      }
      ready = merged.applyToProcessEnvironment(inherited, scope).then(() => {
        for (const [key, value] of Object.entries(inherited)) {
          if (value !== process.env[key] || Object.hasOwn(env, key)) env[key] = value;
        }
      });
    }
    // Keep open/show/input ordered even when only the parent awaits a collection.
    if (ready || parent?.preparing) {
      term.preparing = Promise.all([ready, parent?.preparing]);
      await term.preparing;
      term.preparing = undefined;
    }
    const parentId = parent?.opened && !parent.closed && !config.hideFromUser ? parent.id : undefined;
    try {
      term.integration = shellIntegration(term, config, env, ext.ExtHostTerminalShellIntegration, input, fixes, listeners);
    } catch (error) {
      send({ type: 'message', level: 'warn', text: 'Terminal shell integration unavailable: ' + error.message });
    }
    term.opened = true;
    const { defaults, userLocal, workspace: own } = configuration;
    const place = defaults.merge(userLocal, own).getValue('terminal.integrated.defaultLocation');
    const usual = place === 'editor' ? TerminalLocation.Editor : undefined;
    const location = config.location?.gpuiProfile ? usual : config.location ?? usual;
    const editor = !config.hideFromUser && (location === TerminalLocation.Editor || Number.isSafeInteger(location?.viewColumn))
      ? { column: targetColumn(location?.viewColumn), preserveFocus: !!location?.preserveFocus }
      : undefined;
    emit(term, 'open', { name, unnamed: config.name ? undefined : true, icon: config.icon?.id, color: config.color ?? config.icon?.color?.id, parentId, editor, integration: term.integration?.launch, quickFixes: !!(term.integration && fixes.capture), custom: term.custom, cwd, shell: config.shellPath, linkProvider,
      completions: completions.options(term),
      dataEvents: !term.custom && !term.integration && listeners.data ? true : undefined,
      args: Array.isArray(config.shellArgs) ? config.shellArgs : config.shellArgs ? [config.shellArgs] : [],
      env, strict: !!config.strictEnv, message: config.initialText });
    await api.$acceptTerminalOpened(term.id, alias, name, { name });
    if (config.location?.gpuiProfile && !config.hideFromUser && !term.closed) {
      emit(term, 'show', { preserveFocus: false });
    }
    // The upstream listener attaches after $createTerminal resolves.
    if (term.custom) setImmediate(() => dispatch(start(term).catch(async error => {
      await close(term, Reason.Extension, 1);
      throw error;
    })));
  }

  function setLinkProvider(enabled) {
    linkProvider = enabled;
    for (const [id, term] of entries) {
      if (id !== term.id || !term.opened) continue;
      term.links = undefined;
      emit(term, 'linkProvider', { enabled });
    }
  }

  async function provideLinks(term, { session, line }) {
    if (!linkProvider || typeof line !== 'string' || line.length > 4096) return;
    // Code - OSS keeps only the most recently queried line for each terminal.
    const query = term.links = { session, ids: new Set() };
    const raw = await api.$provideLinks(term.id, line);
    if (term.closed || term.links !== query) return;
    const links = [];
    for (const { id, startIndex, length, label } of raw) {
      if (!Number.isSafeInteger(startIndex) || !Number.isSafeInteger(length)
        || startIndex < 0 || length <= 0 || startIndex + length > line.length) continue;
      query.ids.add(id);
      links.push({ id, startIndex, length, label: typeof label === 'string' ? label.slice(0, 512) : undefined });
      if (links.length >= 128) break;
    }
    emit(term, 'links', { session, links });
  }

  async function task(name, append) {
    const term = allocate(undefined, name, true, true);
    term.append = append;
    const ended = new Promise(resolve => { term.finish = resolve; });
    await api.$acceptTerminalOpened(term.id, undefined, name, { name });
    return {
      id: term.id,
      complete: code => completeCustomTerminal(term, api, code, result => close(term, Reason.Process, result)),
      async run() { await start(term); return ended; },
      stop: () => close(term, Reason.User),
    };
  }

  return {
    task,
    desktopTask: taskTerminals && createTaskTerminals({ allocate, api, close, emit, start, input, reason: Reason }),
    refreshCompletions: completions.refresh,
    refreshEnvironment: environment.refresh,
    quickFixes: () => fixes.showActive(active),
    async shutdown() {
      completions.cancel(active);
      await Promise.allSettled([...new Set(entries.values())].map(term => term.integration?.close()));
    },
    shellService: {
      $executeCommand(id, line) { entries.get(id)?.integration?.execute(line); },
    },
    find(command) {
      // Only request the native widget. No query or screen contents cross the bridge.
      if (active && (!active.task || active.desktopTask) && !active.closed) emit(active, 'find', { command });
    },
    async chooseProfile() {
      // An unactivated declaration can still be selected. Once explicitly
      // unregistered it stays unavailable until a provider registers again.
      const available = profiles.filter(p => profileProviders.get(p.id) !== null)
        .map(p => ({ ...p, registration: profileProviders.get(p.id) }));
      if (!available.length) {
        send({ type: 'message', level: 'info', text: 'No loaded extensions contribute terminal profiles.' });
        return;
      }
      const choice = await request({
        type: 'pick', title: 'Create New Terminal', placeholder: 'Select a terminal profile',
        items: available.map(({ label, owner }, handle) => ({ handle, label, description: owner })),
      });
      if (!choice.ok || !Number.isSafeInteger(choice.value)) return;
      const profile = available[choice.value];
      if (!profile) return;
      const location = { gpuiProfile: true };
      if (workspace.folders.length > 1) {
        const choices = workspace.folders.slice();
        const folder = await request({
          type: 'pick', title: 'Create New Terminal', placeholder: 'Select the working directory for the new terminal',
          items: choices.map(({ name, index, uri }) => ({ handle: index, label: name, description: uri.fsPath })),
        });
        if (!folder.ok || !Number.isSafeInteger(folder.value) || !choices[folder.value]) return;
        location.gpuiFolder = choices[folder.value].uri.fsPath;
        if (!workspace.folders.some(f => f.uri.fsPath === location.gpuiFolder)) return;
      }
      await activate('onTerminalProfile:' + profile.id);
      const provider = profileProviders.get(profile.id);
      if (provider === null || (profile.registration && profile.registration !== provider)) return;
      if (provider?.owner.toLowerCase() !== profile.owner.toLowerCase()) {
        throw new Error(profile.owner + ' did not register terminal profile ' + profile.id);
      }
      // Both upstream launch paths forward the workbench location to $createTerminal.
      // Mark just this launch for reveal, even if another terminal opens concurrently.
      await api.$createContributedProfileTerminal(profile.id, { location });
    },
    async handle(event) {
      const { op, id, text, columns, rows } = event;
      const term = entries.get(id);
      if (op === 'select') return select(term);
      // Shells of the workbench only have suggestions in common with the rest.
      if (op === 'shellReady') return void dispatch(completions.shellReady(event));
      if (op === 'completeShell') return void dispatch(completions.completeShell(event));
      if (op === 'cancelShell') return completions.cancelShell(event);
      if (!term || term.task && !term.desktopTask) return;
      if (term.desktopTask) {
        if (op === 'exit') {
          await finishData(term);
          return term.finish?.(event.code, term.stopping !== undefined, event.error);
        }
        if (op === 'pid' && !term.finished) await term.processId(event.pid);
      }
      if (op === 'shellOutput') {
        if (term.finished || term.custom || typeof event.data !== 'string') return;
        if (term.integration) return term.integration.write(Buffer.from(event.data, 'base64'));
        term.output?.(event.data);
        if (!listeners.data) return;
        const decoder = term.decoder ??= new StringDecoder();
        const text = decoder.write(Buffer.from(event.data, 'base64'));
        if (text) return listeners.data(term.id, text);
        return;
      }
      if (op === 'shellInput') {
        completions.cancel(term);
        return term.integration?.inputChanged();
      }
      if (op === 'complete') {
        dispatch(completions.complete(term, event));
        return;
      }
      if (op === 'cancelCompletion') return completions.cancel(term, event.session);
      if (op === 'showQuickFixes') {
        dispatch(fixes.show(term, event.session));
        return;
      }
      if (op === 'links') {
        dispatch(provideLinks(term, event));
        return;
      }
      if (op === 'activateLink' && linkProvider && term.links?.session === event.session
        && term.links?.ids.has(event.link)) {
        dispatch(api.$activateLink(id, event.link));
        return;
      }
      if (op === 'close') return close(term, Reason.User);
      if (op === 'exit') return close(term, Reason.Process, event.code);
      if (op === 'pid') {
        term.shell = event.shell || undefined;
        if (term.shell) api.$acceptTerminalShellType(id, term.shell);
        if (term.shell && term.integration) dispatch(completions.wake(term.shell));
        return api.$acceptTerminalProcessId(id, event.pid);
      }
      if (op === 'input') {
        await api.$acceptTerminalInteraction(id);
        return input(term, text);
      }
      if (op === 'resize') {
        term.dimensions = { columns, rows };
        await api.$acceptTerminalDimensions(id, columns, rows);
        if (term.started) await api.$acceptProcessResize(id, columns, rows);
      }
    },
    service: {
      ...fixes.service,
      ...completions.service,
      $registerProcessSupport(supported) { menus.setTerminalProcessSupported(supported); },
      $startSendingDataEvents() { setDataEvents(true); },
      $stopSendingDataEvents() { setDataEvents(false); },
      $startSendingCommandEvents() {
        listeners.command ??= (id, command) => api.$acceptDidExecuteCommand(id, command);
      },
      $stopSendingCommandEvents() {
        listeners.command = undefined;
        for (const [id, term] of entries) if (id === term.id) term.integration?.discardCommandOutput();
      },
      $startLinkProvider() { setLinkProvider(true); },
      $stopLinkProvider() { setLinkProvider(false); },
      $registerProfileProvider(id, owner) { profileProviders.set(id, { owner }); },
      $unregisterProfileProvider(id) { profileProviders.set(id, null); },
      $setEnvironmentVariableCollection(id, _persistent, entries, descriptions) {
        if (entries?.length) collections.set(id, { map: new Map(entries), descriptionMap: new Map(descriptions) });
        else collections.delete(id);
        environment.refresh();
      },
      $createTerminal: open,
      $dispose: async id => close(await lookup(id), Reason.Extension),
      $sendText: async (id, text, execute) => input(await lookup(id), text + (execute ? '\r' : '')),
      async $show(id, preserveFocus) {
        const term = await lookup(id);
        if (term?.desktopTask && !term.opened) {
          term.showRequested = true;
          term.preserveFocus = !!preserveFocus;
        } else if (term) emit(term, term.task && !term.desktopTask ? 'showTasks' : 'show', { preserveFocus: !!preserveFocus });
      },
      async $hide(id) {
        const term = await lookup(id);
        if (term?.desktopTask && !term.opened) term.showRequested = false;
        else if (term) emit(term, term.task && !term.desktopTask ? 'hideTasks' : 'hide');
      },
      $sendProcessData(id, text) {
        const term = entries.get(id);
        if (!term || term.finished) return;
        if (term.task) term.append(text);
        if (!term.task || term.desktopTask) emit(term, 'data', { text });
        if (text) return listeners.data?.(term.id, text);
      },
      $sendProcessReady: (id, pid) => api.$acceptTerminalProcessId(id, pid > 0 ? pid : undefined),
      $sendProcessProperty(id, property) {
        const term = entries.get(id);
        if (!term || term.finished) return;
        if (property.type === 'title' && typeof property.value === 'string') {
          term.name = property.value;
          if (!term.task || term.desktopTask) emit(term, 'title', { name: term.name });
          return api.$acceptTerminalTitleChange(id, term.name);
        }
      },
      $sendProcessExit(id, code) {
        const term = entries.get(id);
        if (term?.completing) return;
        if (term?.desktopTask) return term.finish?.(code);
        return close(term, Reason.Process, code);
      },
    },
  };
}
