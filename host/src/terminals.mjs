import { completeCustomTerminal, createTaskTerminals } from './tasks/terminals.mjs';
import { taskFolder } from './tasks/configuration.mjs';
import { targetColumn } from './tabs.mjs';
import { ProcessPropertyType, TerminalExitReason as Reason, TerminalLocation } from 'vs/platform/terminal/common/terminal.js';
import { randomUUID } from 'node:crypto';
import { basename, resolve } from 'node:path';
import { StringDecoder } from 'node:string_decoder';
import { createTerminalCompletions } from './terminal-completions.mjs';
import { createTerminalEnvironment } from './terminal-environment.mjs';
import { createTerminalFixes } from './terminal-fixes.mjs';
import { shellReports } from './terminal-shell.mjs';
import { iconPicture } from './item-icons.mjs';
import { startThere, toldFolder } from './remote/starts.mjs';
import { filePath } from './documents.mjs';
import { URI } from 'vs/base/common/uri.js';
import { keyOf } from './texts.mjs';
import { say } from './words.mjs';
import { containingFolder, firstFolder, isMulti, namedFolder } from './workspace.mjs';

// The number of the API for a group beside the active one.
const SIDE = -2;

function workingDirectory(workspace, config, activeFile) {
  const { cwd, location } = config;
  // A file URI already identifies a literal path, even if its filename
  // contains characters that look like a workspace variable.
  if (cwd && typeof cwd === 'object') return filePath(cwd);
  const active = activeFile && containingFolder(workspace.folders, activeFile);
  const chosen = location?.gpuiFolder && workspace.folders.find(folder => keyOf(folder.uri) === location.gpuiFolder);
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
export function createTerminals({ menus, configuration, ext, send, dispatch, workspace, activeFile, report, activate, request, extensions, taskTerminals, execute, log, storage, far }) {
  const api = ext.ExtHostTerminalService;
  const integration = ext.ExtHostTerminalShellIntegration;
  const entries = new Map();
  // The shells that someone opened, by the numbers of the workbench.
  const shells = new Map();
  const profileProviders = new Map();
  const profiles = [];
  function add(list) {
    for (const { contributes, identifier } of list) {
      const items = contributes?.terminal?.profiles;
      if (!Array.isArray(items)) continue;
      for (const profile of items) {
        if (typeof profile?.id === 'string' && profile.id && typeof profile.title === 'string') {
          profiles.push({ id: profile.id, label: profile.title, owner: identifier.value,
            icon: typeof profile.icon === 'string' ? profile.icon.replace(/^\$\((.*)\)$/, '$1') : undefined,
            color: typeof profile.color === 'string' ? profile.color : undefined });
        }
      }
    }
    tellProfiles();
  }
  // An unactivated declaration can still be selected. Once explicitly
  // unregistered it stays unavailable until a provider registers again.
  const available = () => profiles.filter(({ id }) => profileProviders.get(id) !== null);
  let told;
  /** The window lists them beside its own. */
  function tellProfiles() {
    const text = JSON.stringify(available());
    if (text === told) return;
    told = text;
    send({ type: 'terminalProfiles', profiles: available() });
  }
  add(extensions);
  const environment = createTerminalEnvironment({ api, workspace, extensions, storage, log, send, far });
  let sequence = 0;
  let active;
  let linkProvider = false;
  const listeners = {};
  const emit = (term, op, data = {}) => send({ type: 'terminal', event:
    { id: term.user ?? term.id, ...term.user !== undefined && { own: true }, op, ...data } });

  const own = (id, op, data) => send({ type: 'terminal', event: { id, own: true, op, ...data } });
  const completions = createTerminalCompletions({ api, emit, own, entries, activate, configuration, log, far,
    active: term => active === term && !term.closed, real: id => shells.get(id) });
  const fixes = createTerminalFixes({ api, extensions, activate, execute, request, dispatch, emit, log,
    active: term => active === term && !term.closed });

  function allocate(alias, name, custom, task) {
    const term = { id: ++sequence, alias, name, custom, task, pending: [] };
    entries.set(term.id, term);
    if (alias) entries.set(alias, term);
    return term;
  }

  // The workbench always tells of the commands in a shell, but of the output
  // only while an extension can read it. Tasks need theirs anyway.
  function tune(term) {
    const { reports } = term;
    if (!reports || !term.opened || term.closed) return;
    const known = reports.known();
    const enabled = !!listeners.data || known && !!(listeners.command || listeners.starts || term.asked || reports.needsOutput());
    const inputs = known && !!fixes.capture;
    if (enabled === !!term.output && inputs === !!term.inputs) return;
    Object.assign(term, { output: enabled, inputs });
    emit(term, 'dataEvents', { enabled, inputs: inputs || undefined });
  }

  function tuneAll() {
    for (const [id, term] of entries) if (id === term.id) tune(term);
  }

  // Code - OSS checks the proposed APIs and subscribes on the first listener.
  function setDataEvents(enabled) {
    if (!!listeners.data === enabled) return;
    listeners.data = enabled ? (id, text) => api.$acceptTerminalProcessData(id, text) : undefined;
    for (const term of entries.values()) term.decoder = undefined;
    tuneAll();
  }

  function follow(term, shell, secret, variables) {
    term.shell = shell || undefined;
    if (term.shell) {
      api.$acceptTerminalShellType(term.id, term.shell);
      dispatch(activate('onTerminal:' + term.shell));
    }
    term.reports.begin(term.shell, secret, variables);
  }

  function reportsOf(term) {
    return shellReports(term, { api: integration, fixes, listeners, far: !!far, settle: () => tune(term),
      run(text) {
        term.asked = true;
        tune(term);
        input(term, text, { run: true });
      },
      known() {
        dispatch(completions.wake(term.shell));
        completions.known(term);
        tune(term);
      },
    });
  }

  /** A shell that someone opened, or that runs again. */
  async function adopt({ id: user, name, path, args, cwd, shell, pid, secret, env, rows, columns }) {
    let term = shells.get(user);
    if (!term) {
      term = allocate(undefined, name, false, false);
      Object.assign(term, { user, opened: true });
      shells.set(user, term);
      dispatch(activate('onTerminal:*'));
      // What the environment of its profile sets can be private.
      api.$acceptTerminalOpened(term.id, undefined, name, { name: undefined, executable: path ?? undefined, args, cwd: toldFolder(cwd) });
      if (linkProvider) emit(term, 'linkProvider', { enabled: true });
    } else if (term.pid === pid) return;
    Object.assign(term, { pid, path, asked: false });
    term.reports?.drop();
    term.reports = reportsOf(term);
    follow(term, shell, secret ?? undefined, env);
    tune(term);
    await api.$acceptTerminalProcessId(term.id, pid ?? undefined);
    if (columns) await api.$acceptTerminalDimensions(term.id, columns, rows);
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
    shells.delete(term.user);
    try {
      await finishData(term);
      await term.reports?.close(code);
      if (active === term) await select(undefined);
      if (term.custom && !term.finished && !term.completing && reason !== Reason.Process) await api.$acceptProcessShutdown(term.id, true);
    } catch (error) { report(error); }
    // The workbench has already closed a shell that ended or that someone closed.
    if (term.user === undefined ? !term.task || term.desktopTask && term.opened : reason === Reason.Extension) emit(term, 'close');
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

  function input(term, text, more) {
    if (!term || term.closed || term.finished) return;
    fixes.clear(term);
    completions.cancel(term);
    if (term.desktopTask && !term.opened) term.pending.push(text);
    else if (!term.custom) emit(term, 'input', { text, ...more });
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
    try { cwd = far ? startThere(far, config.location?.gpuiFolder ? URI.parse(config.location.gpuiFolder, true) : config.cwd) : workingDirectory(workspace, config, activeFile()); }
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
    const parent = config.location?.splitActiveTerminal ? active : entries.get(config.location?.gpuiBeside ?? config.location?.parentTerminal);
    const term = allocate(alias, name, custom, false);
    const env = Object.assign(Object.create(null), config.env);
    // Inherit only the values affected by a collection. Never mutate the host
    // environment or send its unrelated variables over the workbench pipe.
    let ready;
    // The other computer has its own, so the window sends the collections there.
    if (!custom && !config.strictEnv && !far && environment.collections.size) {
      const folder = containingFolder(workspace.folders, cwd);
      const scope = folder && { workspaceFolder: folder };
      const merged = environment.merged();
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
    const beside = parent?.opened && !parent.closed ? parent : undefined;
    if (!custom) {
      term.reports = reportsOf(term);
      term.secret = config.shellIntegrationNonce || randomUUID();
      term.output = !!listeners.data;
    }
    term.opened = true;
    const { defaults, userLocal, workspace: own } = configuration;
    const place = defaults.merge(userLocal, own).getValue('terminal.integrated.defaultLocation');
    const usual = place === 'editor' ? TerminalLocation.Editor : undefined;
    const asked = { editor: TerminalLocation.Editor, view: TerminalLocation.Panel, beside: { viewColumn: SIDE } }[config.location?.gpuiPlace];
    const location = config.location?.gpuiProfile ? asked ?? usual : config.location ?? usual;
    const hidden = config.hideFromUser || undefined;
    if (!hidden) dispatch(activate('onTerminal:*'));
    const editor = (location === TerminalLocation.Editor || Number.isSafeInteger(location?.viewColumn))
      ? { column: targetColumn(location?.viewColumn), preserveFocus: !!location?.preserveFocus }
      : undefined;
    emit(term, 'open', { name, unnamed: config.name ? undefined : true, icon: config.icon?.id, picture: iconPicture(config.icon)?.picture,
      color: config.color ?? config.icon?.color?.id, parentId: beside?.user ?? beside?.id, parentOwn: beside?.user === undefined ? undefined : true,
      hidden, editor, secret: term.secret, custom: term.custom, cwd, shell: config.shellPath, linkProvider,
      completions: completions.options(term), dataEvents: term.output || undefined,
      args: Array.isArray(config.shellArgs) ? config.shellArgs : config.shellArgs ? [config.shellArgs] : [],
      line: far && typeof config.shellArgs === 'string' || undefined,
      env, strict: !!config.strictEnv, message: config.initialText ? config.initialText + '\r\n' : undefined });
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
    if (!linkProvider || typeof line !== 'string') return;
    // Code - OSS keeps only the most recently queried line for each terminal.
    const query = term.links = { session, ids: new Set() };
    const raw = await api.$provideLinks(term.id, line);
    if (term.closed || term.links !== query) return;
    const links = [];
    for (const { id, startIndex, length, label } of raw) {
      if (!Number.isSafeInteger(startIndex) || !Number.isSafeInteger(length)
        || startIndex < 0 || length <= 0 || startIndex + length > line.length) continue;
      query.ids.add(id);
      links.push({ id, startIndex, length, label: typeof label === 'string' ? label : undefined });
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
    add, task,
    desktopTask: taskTerminals && createTaskTerminals({ allocate, api, close, emit, start, input, reason: Reason,
      showProblems: () => dispatch(execute('workbench.actions.view.problems')),
      folderOf: task => isMulti(workspace) ? taskFolder(task, workspace)?.name : undefined }),
    refreshCompletions: completions.refresh,
    refreshEnvironment: environment.refresh,
    /** What extensions said about the environment the last time. */
    start: environment.start,
    quickFixes: () => fixes.showActive(active),
    async shutdown() {
      completions.cancel(active);
      environment.store();
      await Promise.allSettled([...new Set(entries.values())].map(term => term.reports?.close()));
    },
    shellService: {
      // An extension can read the output of every command that it hears of, so it
      // has to come from the start of the first one.
      $startHearingShells() { listeners.starts = true; tuneAll(); },
      $stopHearingShells() { listeners.starts = false; tuneAll(); },
      $executeCommand(id, line) {
        const term = entries.get(id);
        if (!term) return;
        void api.$acceptTerminalInteraction(term.id);
        term.reports?.execute(line);
      },
    },
    find(command) {
      // Only request the native widget. No query or screen contents cross the bridge.
      if (active && (!active.task || active.desktopTask) && !active.closed) emit(active, 'find', { command });
    },
    /** Start a terminal of an extension. The window has the list of all profiles, and starts its own. */
    async startProfile(options) {
      const { profileName, id, extension, location: place, beside, folder: root, cwd } = options ?? {};
      const same = p => id ? p.id === id && p.owner === extension : !!profileName && p.label === profileName;
      const profile = available().find(same);
      if (!profile) {
        if (id) throw new Error(`No terminal profile provider registered for id "${id}"`);
        const arg = { profileName, location: place, sought: true };
        return void await request({ type: 'nativeCommand', id: 'workbench.action.terminal.newWithProfile', arg });
      }
      const registration = profileProviders.get(profile.id);
      const gpuiBeside = beside ? (beside.own ? shells : entries).get(beside.id)?.id : undefined;
      const location = { gpuiProfile: true, gpuiPlace: place, gpuiBeside };
      const given = root && workspace.folders.find(folder => keyOf(folder.uri) === keyOf(URI.parse(root)));
      if (given) location.gpuiFolder = keyOf(given.uri);
      else if (workspace.folders.length > 1) {
        const choices = workspace.folders.slice();
        const folder = await request({
          type: 'pick', title: say('Create New Terminal'), placeholder: 'Select the working directory for the new terminal',
          items: choices.map(({ name, index, uri }) => ({ handle: index, label: name, description: far ? uri.path : uri.fsPath })),
        });
        if (!folder.ok || !Number.isSafeInteger(folder.value) || !choices[folder.value]) return;
        location.gpuiFolder = keyOf(choices[folder.value].uri);
        if (!workspace.folders.some(f => keyOf(f.uri) === location.gpuiFolder)) return;
      }
      await activate('onTerminalProfile:' + profile.id);
      const provider = profileProviders.get(profile.id);
      if (provider === null || (registration && registration !== provider)) return;
      if (provider?.owner.toLowerCase() !== profile.owner.toLowerCase()) {
        throw new Error(profile.owner + ' did not register terminal profile ' + profile.id);
      }
      // Both upstream launch paths forward the workbench location to $createTerminal.
      // Mark just this launch for reveal, even if another terminal opens concurrently.
      await api.$createContributedProfileTerminal(profile.id, { location, cwd: cwd ? URI.parse(cwd) : undefined });
    },
    /** The number of a terminal for extensions. */
    number: ({ id, own }) => (own ? shells : entries).get(id)?.id,
    async handle(event) {
      const { op, text, columns, rows } = event;
      const term = event.own ? shells.get(event.id) : entries.get(event.id);
      const id = term?.id;
      if (op === 'shellOpened') return adopt(event);
      if (op === 'select') return select(term);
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
        if (op === 'input' && (term.finished || !term.custom)) {
          // Any key closes the terminal of a task that is done.
          return term.finished ? close(term, Reason.Process) : undefined;
        }
      }
      if (op === 'shellOutput') {
        if (term.finished || term.custom || typeof event.data !== 'string') return;
        if (term.reports) return term.reports.write(Buffer.from(event.data, 'base64'));
        term.output?.(event.data);
        if (!listeners.data) return;
        const decoder = term.decoder ??= new StringDecoder();
        const text = decoder.write(Buffer.from(event.data, 'base64'));
        if (text) return listeners.data(term.id, text);
        return;
      }
      if (op === 'shellInput') {
        completions.cancel(term);
        term.reports?.inputChanged();
        return api.$acceptTerminalInteraction(id);
      }
      if (op === 'selection') return api.$acceptTerminalSelection(id, text ?? undefined);
      if (op === 'title') {
        term.name = event.title;
        return api.$acceptTerminalTitleChange(id, event.title);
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
      if (op === 'close') return close(term, ...term.ended ?? [Reason.User]);
      if (op === 'exit') {
        const how = [Reason.Process, event.code ?? undefined];
        // The workbench closes its own shells, or keeps one that failed.
        if (term.user !== undefined) term.ended = how;
        else return close(term, ...how);
        return;
      }
      if (op === 'pid') {
        if (term.reports) follow(term, event.shell, event.integrated ? term.secret : undefined);
        return api.$acceptTerminalProcessId(id, event.pid);
      }
      if (op === 'input') {
        await api.$acceptTerminalInteraction(id);
        return input(term, text);
      }
      if (op === 'resize') {
        // A pseudoterminal hears how much room there is, also if it wants less.
        const { room = { columns, rows } } = event;
        term.dimensions = room;
        await api.$acceptTerminalDimensions(id, columns, rows);
        if (term.started) await api.$acceptProcessResize(id, room.columns, room.rows);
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
        tuneAll();
      },
      $stopSendingCommandEvents() {
        listeners.command = undefined;
        for (const [id, term] of entries) if (id === term.id) term.reports?.discardCommandOutput();
        tuneAll();
      },
      $startLinkProvider() { setLinkProvider(true); },
      $stopLinkProvider() { setLinkProvider(false); },
      $registerProfileProvider(id, owner) { profileProviders.set(id, { owner }); tellProfiles(); },
      $unregisterProfileProvider(id) { profileProviders.set(id, null); tellProfiles(); },
      $setEnvironmentVariableCollection: environment.set,
      $createTerminal: open,
      $dispose: async id => close(await lookup(id), Reason.Extension),
      async $sendText(id, text, execute) {
        const term = await lookup(id);
        if (!term) return;
        text = text.replace(/\r?\n/g, '\r');
        if (execute && !text.endsWith('\r')) text += '\r';
        await input(term, text);
        return api.$acceptTerminalInteraction(term.id);
      },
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
        if (property.type === ProcessPropertyType.OverrideDimensions && (!term.task || term.desktopTask)) {
          emit(term, 'size', { rows: property.value?.rows, columns: property.value?.cols });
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
