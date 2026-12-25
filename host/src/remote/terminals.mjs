// Terminals on the other computer. The server there owns their programs, so
// they go on when the connection is lost for a while.
import { randomUUID } from 'node:crypto';
import { Emitter, Event } from 'vs/base/common/event.js';
import { OperatingSystem } from 'vs/base/common/platform.js';
import { URI } from 'vs/base/common/uri.js';
import { Extensions } from 'vs/platform/configuration/common/configurationRegistry.js';
import { Registry } from 'vs/platform/registry/common/platform.js';
import { registerTerminalPlatformConfiguration } from 'vs/platform/terminal/common/terminalPlatformConfiguration.js';
import { UrlFinder } from 'vs/workbench/contrib/remote/browser/urlFinder.js';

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
  const system = systems[environment.os], workspace = randomUUID();
  const at = path => URI.from({ scheme: 'vscode-remote', authority, path });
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
    terminals.listen('$onExecuteCommand')(({ reqId, persistentProcessId }) => {
      if (numbers.has(persistentProcessId)) quiet(call('$sendCommandResult', reqId, true, 'This window can\'t do that yet.'));
    });
  }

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
          call('$getProfiles', asker, get('profiles'), get('defaultProfile') ?? undefined, false),
          call('$getDefaultSystemShell', undefined),
        ]);
        return { value: { system, shell, profiles: profiles.map(({ profileName, path, args, env, icon, color, overrideName, isDefault }) =>
          ({ name: profileName, path, args, env, icon: icon?.id, color, overrides: !!overrideName, usual: !!isDefault })) } };
      } finally { answers.dispose(); }
    },
    /** Start a program. `start` is a folder, and `settings` has what the server looks at itself. */
    open({ terminal, columns, rows, root, name, start, shell, task = false, settings, inherit = true, scripts = false, reports = false, secret = '', changes = [] }) {
      return begin(terminal, async know => {
        const executable = shell.path || await call('$getDefaultSystemShell', undefined);
        const folder = { uri: at(root), name, index: 0 };
        const { persistentTerminalId: id } = await terminals.call('$createProcess', {
          configuration: { 'terminal.integrated.detectLocale': 'auto', ...settings },
          resolvedVariables: {}, envVariableCollections: changes,
          shellLaunchConfig: { name: shell.name, executable, args: shell.args, env: shell.env, cwd: start && at(start), type: task ? 'Task' : undefined, useShellEnvironment: inherit,
            shellIntegrationEnvironmentReporting: reports },
          workspaceId: workspace, workspaceName: name, workspaceFolders: [folder], activeWorkspaceFolder: folder, activeFileResource: undefined,
          shouldPersistTerminal: false, cols: columns, rows, unicodeVersion: '11', resolverEnv: {},
          options: { shellIntegration: { enabled: scripts, suggestEnabled: false, nonce: secret }, windowsUseConptyDll: false,
            environmentVariableCollections: undefined, workspaceFolder: undefined, isScreenReaderOptimized: false },
        });
        know(id);
        const problem = await call('$start', id);
        if (problem?.message) {
          quiet(call('$shutdown', id, true));
          throw new Error(problem.message);
        }
        return { process: id };
      });
    },
    /** Come back to a program over a new connection. It shows again what it has printed. */
    attach({ terminal, process, pid, columns, rows }) {
      return begin(terminal, async know => {
        await call('$attachToProcess', process, pid);
        know(process);
        await call('$start', process);
        await quiet(call('$resize', process, columns, rows));
        return { process };
      });
    },
    type: ({ terminal, text }) => then(terminal, id => call('$input', id, text)),
    resize: ({ terminal, columns, rows }) => then(terminal, id => call('$resize', id, columns, rows)),
    /** The app has shown so much of the output. The program waits while it is too far ahead. */
    seen: ({ terminal, chars }) => then(terminal, id => call('$acknowledgeDataEvent', id, chars)),
    signal: ({ terminal, name }) => then(terminal, id => call('$sendSignal', id, name)),
    close: ({ terminal }) => then(terminal, id => call('$shutdown', id, true)),
    /** The window goes, and its programs with it. */
    async leave() {
      const ends = [...numbers.keys()].map(id => quiet(call('$shutdown', id, true)));
      await Promise.race([Promise.all(ends), new Promise(done => setTimeout(done, PATIENCE).unref())]);
    },
  };
}
