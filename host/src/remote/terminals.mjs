// Terminals on the other computer. The server there owns their programs, so
// they go on when the connection is lost for a while.
import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { Emitter, Event } from 'vs/base/common/event.js';
import { OperatingSystem } from 'vs/base/common/platform.js';
import { URI } from 'vs/base/common/uri.js';
import { Extensions } from 'vs/platform/configuration/common/configurationRegistry.js';
import { Registry } from 'vs/platform/registry/common/platform.js';
import { TitleEventSource } from 'vs/platform/terminal/common/terminal.js';
import { registerTerminalPlatformConfiguration } from 'vs/platform/terminal/common/terminalPlatformConfiguration.js';
import { getSingleFolderWorkspaceIdentifier } from 'vs/platform/workspaces/node/workspaces.js';
import { UrlFinder } from 'vs/workbench/contrib/remote/browser/urlFinder.js';
import { orderOf } from './code.mjs';

const PATIENCE = 1000;
const systems = { [OperatingSystem.Windows]: 'windows', [OperatingSystem.Macintosh]: 'osx', [OperatingSystem.Linux]: 'linux' };

/** The settings that the user has, on top of those of VS Code for that system. */
function withDefaults(name, value) {
  registerTerminalPlatformConfiguration();
  const usual = Registry.as(Extensions.Configuration).getConfigurationProperties()[name]?.default;
  return usual && typeof usual === 'object' ? { ...usual, ...value } : value ?? usual;
}

/** `terminals` is the channel of the server. Whatever happens in a terminal goes to `send`, with the number that the app gave it. */
export function createTerminals({ terminals, environment, authority, send, log }) {
  const system = systems[environment.os];
  const at = path => URI.from({ scheme: 'vscode-remote', authority, path });
  // The server keeps the terminals of a folder for its next window. One without a folder has a name of its own.
  const workspaceId = (root, window) => window ?? getSingleFolderWorkspaceIdentifier(at(root)).id;
  const all = new Map(), numbers = new Map();
  const quiet = promise => promise.catch(error => log(`A terminal of the other computer: ${error.message}`));
  const call = (name, ...values) => terminals.call(name, values);
  const forget = terminal => {
    const one = all.get(terminal);
    if (one) over.fire(one);
    numbers.delete(one?.id);
    all.delete(terminal);
  };

  // Programs print where a browser can reach them.
  const begun = new Emitter(), over = new Emitter(), none = { onDidNewSession: Event.None, onDidEndSession: Event.None };
  const finder = new UrlFinder({ instances: [], onDidCreateInstance: begun.event, onDidDisposeInstance: over.event }, none);
  finder.onDidMatchLocalUrl(address => send({ type: 'printed', ...address }));

  let variables;
  /** Only the names that a path of a shell can have. */
  async function resolve(texts) {
    const env = await (variables ??= call('$getEnvironment'));
    const get = name => system === 'windows' ? Object.entries(env).find(([key]) => key.toLowerCase() === name.toLowerCase())?.[1] : env[name];
    return texts.map(text => text.replace(/\$\{(?:env:([^}]+)|(userHome))\}/g, (_, name, home) => home ? environment.userHome.fsPath : get(name) ?? ''));
  }

  let listens = false;
  function listen() {
    if (listens) return;
    listens = true;
    // The server tells every window about all terminals.
    const on = (event, act) => terminals.listen(event)(({ id, ...more }) => {
      const terminal = numbers.get(id);
      if (terminal !== undefined) act({ type: 'terminal', terminal }, more, id);
    });
    on('$onProcessDataEvent', (about, { event }) => {
      const text = typeof event === 'string' ? event : event.data;
      all.get(about.terminal)?.printed.fire(text);
      send({ ...about, chars: text.length }, Buffer.from(text));
    });
    on('$onProcessReplayEvent', (about, { event }) => {
      send({ ...about, again: true }, Buffer.from(event.events.map(({ data }) => data).join('')));
    });
    on('$onProcessReadyEvent', (about, { event }) => send({ ...about, pid: event.pid }));
    on('$onDidChangeProperty', (about, { property: { type, value } }) => {
      if (type === 'title') send({ ...about, title: value ?? '' });
      if (type === 'hasChildProcesses') send({ ...about, busy: !!value });
    });
    on('$onProcessExitEvent', (about, { event }) => {
      forget(about.terminal);
      send({ ...about, code: event ?? 0 });
    });
    // Another window wants to know whether this one still shows it.
    on('$onProcessOrphanQuestion', (_, __, id) => quiet(call('$orphanQuestionReply', id)));
    // Someone has started `code` in the terminal.
    terminals.listen('$onExecuteCommand')(({ reqId: request, persistentProcessId, commandId, commandArgs }) => {
      if (!numbers.has(persistentProcessId)) return;
      const order = orderOf(commandId, commandArgs);
      if (order) send({ type: 'code', request, ...order });
      else answer({ request, error: `Invalid remote cli command: ${commandId}` });
    });
  }
  const answer = ({ request, error, text }) => quiet(call('$sendCommandResult', request, error !== undefined, error ?? text));

  /** What is asked before the program runs has to wait for it. */
  async function begin(terminal, start) {
    listen();
    const begins = Promise.withResolvers(), printed = new Emitter(), one = { begins: begins.promise, printed, onData: printed.event };
    one.begins.catch(() => {});
    begun.fire(one);
    all.set(terminal, one);
    const know = id => numbers.set(one.id = id, terminal);
    try {
      const value = await start(know);
      begins.resolve();
      return { value };
    } catch (error) {
      forget(terminal);
      begins.reject(error);
      throw error;
    }
  }
  async function then(terminal, act) {
    const one = all.get(terminal);
    // It can have ended a moment ago.
    if (await one?.begins.then(() => all.get(terminal) === one, () => false)) await quiet(act(one.id));
    return {};
  }
  async function follow(know, process, pid, columns, rows) {
    await call('$attachToProcess', process, pid);
    know(process);
    await call('$start', process);
    await quiet(call('$resize', process, columns, rows));
    return { process };
  }

  const leaving = new Set(), shown = new Map();
  /** Let a program go on without this window. */
  function detach(terminal) {
    const work = then(terminal, id => {
      forget(terminal);
      shown.delete(id);
      return call('$detachFromProcess', id, true);
    });
    leaving.add(work);
    return work.finally(() => leaving.delete(work));
  }
  const about = ({ id: process, pid, title, titleSource, icon, color, cwd, workspaceName, shellIntegrationNonce }) =>
    ({ process, pid, title, named: titleSource === TitleEventSource.Api, icon: icon?.id, color, folder: cwd, workspace: workspaceName, secret: shellIntegrationNonce });

  return {
    /** The shells of that system, by the settings of the user. */
    async shells({ settings = {} }) {
      // Another question can be on its way with other settings.
      const asker = randomUUID();
      const get = group => {
        const name = `terminal.integrated.${group}.${system}`;
        return withDefaults(name, settings[name]);
      };
      const answers = terminals.listen('$onPtyHostRequestResolveVariablesEvent')(async ({ requestId, workspaceId, originalText }) => {
        if (workspaceId === asker) quiet(call('$acceptPtyHostResolvedVariables', requestId, await resolve(originalText)));
      });
      try {
        const [profiles, shell] = await Promise.all([
          call('$getProfiles', asker, get('profiles'), get('defaultProfile') ?? undefined, true),
          call('$getDefaultSystemShell', undefined),
        ]);
        return { value: { system, shell, profiles: profiles.map(({ profileName, path, args, env, icon, color, overrideName, isDefault, isAutoDetected, isUnsafePath, requiresUnsafePath }) =>
          ({ name: profileName, path, args, env, icon: icon?.id, color, overrides: !!overrideName, usual: !!isDefault, detected: !!isAutoDetected,
            open: isUnsafePath ? path : requiresUnsafePath || undefined })) } };
      } finally { answers.dispose(); }
    },
    /** Start a program. `start` is a folder, and `settings` has what the server looks at itself. */
    open({ terminal, columns, rows, root, window, name, start, shell, task = false, settings, inherit = true, scripts = false, reports = false, secret = '', changes = [], keeps = false, anywhere = false, kept }) {
      return begin(terminal, async know => {
        // The one from the last time can still be there.
        if (kept) try { return await follow(know, kept.process, kept.pid, columns, rows); } catch {}
        const executable = shell.path || await call('$getDefaultSystemShell', undefined);
        const folder = { uri: at(root), name, index: 0 };
        const create = async start => {
          const { persistentTerminalId: id } = await terminals.call('$createProcess', {
            configuration: { 'terminal.integrated.detectLocale': 'auto', ...settings },
            resolvedVariables: {}, envVariableCollections: changes,
            shellLaunchConfig: { name: shell.name, executable, args: shell.args, env: shell.env, cwd: start && at(start), type: task ? 'Task' : undefined, useShellEnvironment: inherit,
              shellIntegrationEnvironmentReporting: reports },
            workspaceId: workspaceId(root, window), workspaceName: name, workspaceFolders: [folder], activeWorkspaceFolder: folder, activeFileResource: undefined,
            shouldPersistTerminal: keeps, cols: columns, rows, unicodeVersion: '11', resolverEnv: {},
            options: { shellIntegration: { enabled: scripts, suggestEnabled: false, nonce: secret }, windowsUseConptyDll: false,
              environmentVariableCollections: undefined, workspaceFolder: undefined, isScreenReaderOptimized: false },
          });
          know(id);
          const problem = await call('$start', id);
          if (problem?.message) {
            // Its end comes later, when the terminal can have another program.
            numbers.delete(id);
            quiet(call('$shutdown', id, true));
          }
          return { process: id, problem: problem?.message };
        };
        let { process, problem } = await create(start);
        // The folder of a terminal from the last time can be gone.
        if (problem && start && anywhere) ({ process, problem } = await create());
        if (problem) throw new Error(problem);
        return { process };
      });
    },
    /** Come back to a program over a new connection. It shows again what it has printed. */
    attach: ({ terminal, process, pid, columns, rows }) => begin(terminal, know => follow(know, process, pid, columns, rows)),
    detach: ({ terminal }) => detach(terminal),
    /** Stop a program whose terminal was closed while there was no connection. */
    async end({ process, pid }) {
      // Mostly it is gone already, and another one can have its number.
      await call('$attachToProcess', process, pid).then(() => call('$shutdown', process, true)).catch(() => {});
      return {};
    },
    /** All programs that no window shows. */
    async sessions() {
      const all = await call('$listProcesses');
      quiet(call('$reduceConnectionGraceTime'));
      return { value: all.filter(({ id }) => !numbers.has(id)).map(about) };
    },
    /** What the last window of this folder has left, in its groups. */
    async layout({ root, window }) {
      const layout = await terminals.call('$getTerminalLayoutInfo', { workspaceId: workspaceId(root, window) });
      quiet(call('$reduceConnectionGraceTime'));
      const left = ({ terminal }) => terminal?.isOrphan && terminal.type !== 'Task' && !numbers.has(terminal.id);
      const groups = (layout?.tabs ?? []).map(({ isActive, activePersistentProcessId, terminals }) => ({
        selected: isActive ? activePersistentProcessId : undefined,
        terminals: terminals.filter(left).map(({ terminal, relativeSize }) => ({ ...about(terminal), width: relativeSize })),
      }));
      return { value: groups.filter(({ terminals }) => terminals.length) };
    },
    /** What the next window needs if this one ends without a word. */
    async arrange({ root, window, groups }) {
      for (const { process, name, title, icon, color } of groups.flatMap(({ terminals }) => terminals)) {
        const now = { name, title, icon, color }, before = shown.get(process);
        if (isDeepStrictEqual(now, before)) continue;
        shown.set(process, now);
        if (name || title) quiet(call('$updateTitle', process, name || title, name ? TitleEventSource.Api : TitleEventSource.Process));
        if (icon && (icon !== before?.icon || color !== before?.color)) quiet(call('$updateIcon', process, false, { id: icon }, color));
      }
      await quiet(terminals.call('$setTerminalLayoutInfo', { workspaceId: workspaceId(root, window), background: null, tabs: groups.map(({ selected, terminals }) => ({
        isActive: selected != null, activePersistentProcessId: selected ?? null,
        terminals: terminals.map(({ process, width }) => ({ terminal: process, relativeSize: width })),
      })) }));
      return {};
    },
    /** What `code` in a terminal prints, or why the window can't do it. */
    async answers(said) {
      await answer(said);
      return {};
    },
    type: ({ terminal, text }) => then(terminal, id => call('$input', id, text)),
    resize: ({ terminal, columns, rows }) => then(terminal, id => call('$resize', id, columns, rows)),
    /** The app has shown so much of the output. The program waits while it is too far ahead. */
    seen: ({ terminal, chars }) => then(terminal, id => call('$acknowledgeDataEvent', id, chars)),
    signal: ({ terminal, name }) => then(terminal, id => call('$sendSignal', id, name)),
    close: ({ terminal }) => then(terminal, id => call('$shutdown', id, true)),
    /** The window goes, and its programs with it. Only those stay that it has let go. */
    async leave() {
      const patience = new Promise(done => setTimeout(done, PATIENCE).unref());
      await new Promise(setImmediate);
      await Promise.race([Promise.all(leaving), patience]);
      const ends = [...numbers.keys()].map(id => quiet(call('$shutdown', id, true)));
      await Promise.race([Promise.all(ends), patience]);
    },
  };
}
