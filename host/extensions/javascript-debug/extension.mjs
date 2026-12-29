// Debugging of JavaScript and TypeScript in Node.js and in browsers. The
// adapter runs in this process, since it only waits for programs. The commands
// have the names of VS Code's own debugger, so that other extensions find them.
import { execFile } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { basename, dirname, isAbsolute, relative, resolve } from 'node:path';
import { promisify } from 'node:util';
import vscode from 'vscode';
import { Debug } from './adapter.mjs';
import { firstPages, linkProvider, openLink, PAGE_TYPES, pageHost, pageProvider } from './browse.mjs';
import { expression, slashes } from './glob.mjs';
import { lenses } from './npm-lens.mjs';
import { listenFor, NAME, newAddress, OPTIONS, variables } from './launch.mjs';
import { profiling } from './profiling.mjs';
import { withTests } from './test-cli.mjs';
import { WINDOW_TYPES } from './window.mjs';

const TYPES = ['node', 'pwa-node', 'node-terminal'];
const SKIP = ['<node_internals>/**'];
const TERMINAL = 'JavaScript Debug Terminal';
const EXTENSION = { name: 'Run Extension', type: 'extensionHost', request: 'launch', args: ['--extensionDevelopmentPath=${workspaceFolder}'] };
// Programs that run the code of a project, though they are in node_modules.
const TOOLS = ['ava', 'esbuild-runner', 'gulp', 'jest', 'mocha', 'nodemon', 'nyc', 'jasmine', 'pm2', 'swc-node', 'ts-node', 'ts-node-dev', 'tsx', 'vitest', 'playwright', 'react-scripts', 'next', 'webpack-cli', 'webpack', 'vite', 'node-dev', 'tape', 'tap', 'c8', '@babel'];

const settings = scope => vscode.workspace.getConfiguration('debug.javascript', scope);
const folderOf = path => path ? vscode.workspace.getWorkspaceFolder(vscode.Uri.file(path)) : undefined;
const firstFolder = () => folderOf(vscode.window.activeTextEditor?.document.uri.fsPath) ?? vscode.workspace.workspaceFolders?.[0];
const json = path => { try { return JSON.parse(readFileSync(path, 'utf8')); } catch { return undefined; } };

/** Sessions that run, and programs that wait for one. */
const running = new Set(), waiting = new Map();
let last = 0;

/** A program has said its address. It belongs to the session of its parent, or gets one. */
async function attach(program, options) {
  for (const debug of running) if (program.ppid && debug.program?.knows(program.ppid)) return debug.meet(program);
  const id = ++last;
  const done = new Promise(resolve => waiting.set(id, { program, done: resolve }));
  const folder = folderOf(program.cwd) ?? firstFolder();
  const name = program.script ? basename(program.script) : program.processId ? 'process ' + program.processId : 'Node.js Process';
  const started = await vscode.debug.startDebugging(folder, { type: 'node', name, skipFiles: SKIP, cwd: program.cwd, ...settings(folder).get('terminalOptions'), ...options, request: 'attach', __program: id });
  if (started) await done;
  else waiting.delete(id);
}

const host = {
  take(id) {
    const found = waiting.get(id);
    waiting.delete(id);
    return found;
  },
  /** The terminal of a configuration with the type `node-terminal`. */
  terminal({ config, env }) {
    const terminal = vscode.window.createTerminal({ name: config.name ?? TERMINAL, cwd: config.cwd, env, iconPath: new vscode.ThemeIcon('debug'), isTransient: true });
    const closed = new Promise(done => {
      const watch = vscode.window.onDidCloseTerminal(other => {
        if (other !== terminal) return;
        watch.dispose();
        done();
      });
    });
    terminal.show(true);
    if (config.command) terminal.sendText(config.command, true);
    return { closed, close: () => terminal.dispose() };
  },
};

/** A terminal where the debugger attaches to every program. */
async function terminalOptions(options = {}) {
  const { cwd, ...rest } = options;
  const server = await listenFor(newAddress(), program => attach(program, rest));
  return { server, name: TERMINAL, cwd, env: variables(server.address, { existing: process.env.NODE_OPTIONS }), iconPath: new vscode.ThemeIcon('debug'), isTransient: true };
}

/** The terminals where programs get the debugger. */
const ours = new WeakSet();

async function debugTerminal(command, folder, options = {}) {
  const { server, ...rest } = await terminalOptions({ cwd: options.cwd ?? folder?.uri.fsPath ?? firstFolder()?.uri.fsPath, ...options });
  const terminal = vscode.window.createTerminal(rest);
  ours.add(terminal);
  const watch = vscode.window.onDidCloseTerminal(other => {
    if (other !== terminal) return;
    watch.dispose();
    server.close();
  });
  terminal.show();
  if (command) terminal.sendText(command, true);
  return terminal;
}

async function runScript(folder, name) {
  let manager;
  try { manager = await vscode.commands.executeCommand('npm.packageManager', folder); } catch { /* That extension is off. */ }
  return `${manager || 'npm'} run ${/^[\w:.-]+$/.test(name) ? name : JSON.stringify(name)}`;
}

/** Choose a script of a `package.json` and debug it. */
async function debugScript(place, wanted) {
  const folders = place ? [vscode.Uri.file(place)] : (vscode.workspace.workspaceFolders ?? []).map(({ uri }) => uri);
  const rows = folders.flatMap(uri => Object.entries(json(resolve(uri.fsPath, 'package.json'))?.scripts ?? {}).map(([name, script]) => ({
    label: folders.length > 1 ? `${basename(uri.fsPath)}: ${name}` : name, description: script, name, uri })));
  if (!rows.length) return void vscode.window.showErrorMessage('No npm scripts found in your package.json.');
  const row = wanted ? rows.find(({ name }) => name === wanted) : rows.length === 1 ? rows[0] : await vscode.window.showQuickPick(rows, { placeHolder: 'Choose a script to debug' });
  if (row) await debugTerminal(await runScript(row.uri, row.name), vscode.workspace.getWorkspaceFolder(row.uri), { cwd: row.uri.fsPath });
}

const run = promisify(execFile);

/** The Node programs that run now. */
async function programs() {
  if (process.platform === 'win32') {
    const { stdout } = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
      "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-CimInstance Win32_Process -Filter \"Name = 'node.exe'\" | Select-Object ProcessId, CommandLine | ConvertTo-Json -Compress"], { windowsHide: true, maxBuffer: 1e8 });
    return [stdout.trim() ? JSON.parse(stdout) : []].flat().map(({ ProcessId, CommandLine }) => ({ pid: ProcessId, command: CommandLine ?? '' }));
  }
  const { stdout } = await run('ps', ['-axww', '-o', 'pid=,command='], { maxBuffer: 1e8 });
  return stdout.split('\n').map(row => /^\s*(\d+)\s+(.*)$/.exec(row)).filter(row => row && /^(\S*\/)?node(\s|$)/.test(row[2])).map(([, pid, command]) => ({ pid: Number(pid), command }));
}

async function pickProcess() {
  const rows = programs().then(all => all.filter(({ pid }) => pid !== process.pid).sort((a, b) => b.pid - a.pid).map(({ pid, command }) => {
    const [, port] = /--inspect(?:-brk|-port)?=(?:[^\s:]*:)?(\d+)/.exec(command) ?? [];
    const [, script] = /^(?:"[^"]*"|\S+)\s*(.*)$/.exec(command) ?? [];
    return { label: basename((script || command).split(/\s+(?=--)/)[0].replaceAll('"', '').split(' ')[0] || 'node'), description: `process id: ${pid}${port ? `, debug port: ${port}` : ''}`, detail: command, value: port ? `${pid}:${port}` : String(pid) };
  }));
  const row = await vscode.window.showQuickPick(rows, { placeHolder: 'Pick the node.js process to attach to', matchOnDescription: true, matchOnDetail: true });
  return row?.value ?? null;
}

/** How to try an extension, if the folder is one. */
function ofExtension(folder) {
  const about = folder && json(resolve(folder.uri.fsPath, 'package.json'));
  if (!about?.engines?.vscode) return;
  const built = typeof about.main === 'string' ? slashes(dirname(about.main)).replace(/^\.\/?/, '') : 'out';
  return { ...EXTENSION, outFiles: [`\${workspaceFolder}/${built && built + '/'}**/*.js`, '!**/node_modules/**'] };
}

/** What to start when nobody has written a configuration. */
function fromContext(folder, resolved) {
  const extension = ofExtension(folder);
  if (extension) return extension;
  const root = folder?.uri.fsPath, editor = vscode.window.activeTextEditor?.document;
  const inFolder = path => resolved ? resolve(root, path) : '${workspaceFolder}/' + slashes(path).replace(/^\.\//, '');
  const config = { type: 'node', request: 'launch', name: 'Launch Program', skipFiles: SKIP };
  const about = root && json(resolve(root, 'package.json'));
  const main = [about?.main, typeof about?.bin === 'string' ? about.bin : Object.values(about?.bin ?? {})[0]].find(path => typeof path === 'string' && existsSync(resolve(root, path)));
  if (editor && !editor.isUntitled && editor.uri.scheme === 'file' && /^(java|type)script(react)?$/.test(editor.languageId) && (resolved || !main)) {
    const path = editor.uri.fsPath, inside = folder && vscode.workspace.getWorkspaceFolder(editor.uri)?.index === folder.index;
    config.program = inside ? inFolder(relative(root, path)) : path;
  } else if (main) config.program = inFolder(main);
  else if (!resolved) config.program = '${workspaceFolder}/index.js';
  return config;
}

const provider = {
  resolveDebugConfiguration(folder, config) {
    if (config.request || config.name) return config;
    const found = fromContext(folder ?? firstFolder(), true);
    if (found.program || found.args) return { ...config, ...found };
    void vscode.window.showErrorMessage('Cannot find a program to debug');
  },
  async resolveDebugConfigurationWithSubstitutedVariables(folder, config) {
    const root = folder?.uri.fsPath ?? vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
    const result = { ...config, __workspace: root };
    if (config.request === 'launch' && config.type !== 'node-terminal' && !config.program && !config.runtimeExecutable && !config.runtimeArgs?.length) {
      void vscode.window.showErrorMessage(`Attribute "program" is missing in the configuration "${config.name ?? config.type}".`);
      return;
    }
    const base = root ?? (config.program ? dirname(config.program) : process.cwd());
    result.cwd = config.cwd ? resolve(base, config.cwd) : base;
    if (config.program && !isAbsolute(config.program)) result.program = resolve(result.cwd, config.program);
    if (config.localRoot) result.localRoot = resolve(base, config.localRoot);
    if (config.envFile) result.envFile = [config.envFile].flat().map(path => resolve(base, path));
    result.runtimeExecutable ??= settings(folder).get('defaultRuntimeExecutable')?.['pwa-node'];
    result.breakOnConditionalError = settings(folder).get('breakOnConditionalError');
    return result;
  },
};

/** The window of an extension that somebody works on. */
const windowProvider = {
  resolveDebugConfiguration(folder, config) {
    return { ...!config.request && !config.name && ofExtension(folder ?? firstFolder()), runtimeExecutable: '${execPath}', args: config.testConfiguration ? [] : EXTENSION.args, autoAttachChildProcesses: false, skipFiles: SKIP, ...config, request: 'launch' };
  },
  async resolveDebugConfigurationWithSubstitutedVariables(folder, config) {
    const root = folder?.uri.fsPath ?? vscode.workspace.workspaceFolders?.[0]?.uri.fsPath, base = root ?? process.cwd();
    if (config.testConfiguration) {
      try {
        config = await withTests({ ...config, testConfiguration: resolve(base, config.testConfiguration) },
          tests => vscode.window.showQuickPick(tests, { placeHolder: 'Select test configuration to run' }));
      } catch (error) {
        void vscode.window.showErrorMessage(error.message);
        return;
      }
      if (!config) return;
    }
    // The app is not what the author of an extension looks for.
    const own = [vscode.env.appRoot, resolve(vscode.env.appRoot, '../builtin')].map(path => slashes(path) + '/**');
    return {
      ...config, __workspace: root, cwd: config.cwd ? resolve(base, config.cwd) : base, continueOnAttach: true,
      ...config.envFile && { envFile: [config.envFile].flat().map(path => resolve(base, path)) },
      skipFiles: [...config.skipFiles, ...own],
      resolveSourceMapLocations: [...config.resolveSourceMapLocations ?? ['**', '!**/node_modules/**'], ...own.map(glob => '!' + glob)],
      breakOnConditionalError: settings(folder).get('breakOnConditionalError'),
    };
  },
};

/** What the list of configurations shows without a file. */
const found = {
  async provideDebugConfigurations(folder) {
    const extension = ofExtension(folder), cwd = folder?.uri.fsPath, scripts = Object.keys(cwd && json(resolve(cwd, 'package.json'))?.scripts || {});
    return [
      ...extension ? [extension] : [],
      { type: 'node-terminal', name: TERMINAL, request: 'launch', cwd },
      ...await Promise.all(scripts.map(async name => ({ type: 'node-terminal', name: `Run Script: ${name}`, request: 'launch', command: await runScript(folder.uri, name), cwd }))),
      { type: 'node', name: 'Run Current File', request: 'launch', program: '${file}', skipFiles: SKIP },
    ];
  },
};

const factory = {
  createDebugAdapterDescriptor() {
    const messages = new vscode.EventEmitter();
    const debug = new Debug(message => messages.fire(message), { ...host, ...pageHost(factory.storage), ended: () => running.delete(debug) });
    running.add(debug);
    return new vscode.DebugAdapterInlineImplementation({
      onDidSendMessage: messages.event,
      handleMessage: message => void debug.receive(message),
      dispose() {
        running.delete(debug);
        debug.finish();
        messages.dispose();
      },
    });
  },
};

/** The variables of Auto Attach for all terminals of the window. */
function autoAttach(collection, given) {
  const address = given ?? newAddress();
  const filter = settings().get('autoAttachFilter', 'disabled');
  if (filter === 'disabled') return;
  const folders = (vscode.workspace.workspaceFolders ?? []).map(({ uri }) => slashes(uri.fsPath));
  const patterns = settings().get('autoAttachSmartPattern', []).filter(glob => !glob.includes('$KNOWN_TOOLS$')).flatMap(glob => {
    const not = glob.startsWith('!'), text = slashes(not ? glob.slice(1) : glob);
    return (text.includes('${workspaceFolder}') ? folders.map(folder => text.replaceAll('${workspaceFolder}', folder)) : [text]).map(text => [not, `^${expression(text)}$`]);
  });
  const known = settings().get('autoAttachSmartPattern', []).some(glob => glob.includes('$KNOWN_TOOLS$')) ? TOOLS : [];
  const own = variables(address, { filter, tools: { known, patterns } });
  collection.append('NODE_OPTIONS', ' ' + OPTIONS);
  collection.replace(NAME, own[NAME]);
  collection.description = 'Lets the debugger attach to Node.js programs that you start.';
  return { ipcAddress: address };
}

async function toggleSkipping(asked) {
  const source = asked?.frameLocation?.source ?? asked?.source;
  const path = typeof asked === 'string' ? asked : source?.path ?? vscode.window.activeTextEditor?.document.uri.fsPath;
  const session = vscode.debug.activeDebugSession;
  if (session && path) await session.customRequest('toggleSkipFileStatus', { resource: path, sourceReference: source?.sourceReference || undefined });
}

export function activate(context) {
  const { commands, debug } = vscode;
  const command = (name, run) => commands.registerCommand(name, run);
  // The profiles of the browsers belong to the folder.
  factory.storage = (context.storageUri ?? context.globalStorageUri).fsPath;
  context.subscriptions.push(
    ...PAGE_TYPES.flatMap(type => [debug.registerDebugAdapterDescriptorFactory(type, factory), debug.registerDebugConfigurationProvider(type, pageProvider(type))]),
    ...['chrome', 'msedge', 'editor-browser'].map(type => debug.registerDebugConfigurationProvider(type, firstPages(type))),
    vscode.window.registerTerminalLinkProvider(linkProvider(terminal => ours.has(terminal) || terminal.name === TERMINAL)),
    command('extension.js-debug.debugLink', address => openLink(typeof address === 'string' ? address : undefined)),
    ...WINDOW_TYPES.flatMap(type => [debug.registerDebugAdapterDescriptorFactory(type, factory), debug.registerDebugConfigurationProvider(type, windowProvider)]),
    debug.registerDebugConfigurationProvider('extensionHost', { provideDebugConfigurations: folder => [ofExtension(folder) ?? { ...EXTENSION, outFiles: ['${workspaceFolder}/out/**/*.js'] }] }),
    ...TYPES.flatMap(type => [debug.registerDebugAdapterDescriptorFactory(type, factory), debug.registerDebugConfigurationProvider(type, provider)]),
    debug.registerDebugConfigurationProvider('node', { provideDebugConfigurations: folder => [fromContext(folder, false)] }),
    debug.registerDebugConfigurationProvider('node', found, vscode.DebugConfigurationProviderTriggerKind.Dynamic),
    vscode.window.registerTerminalProfileProvider('extension.js-debug.debugTerminal', {
      async provideTerminalProfile() {
        const { server, ...options } = await terminalOptions({ cwd: firstFolder()?.uri.fsPath });
        context.subscriptions.push({ dispose: () => server.close() });
        return new vscode.TerminalProfile(options);
      },
    }),
    command('extension.js-debug.createDebuggerTerminal', async (text, folder, options) => { await debugTerminal(typeof text === 'string' ? text : undefined, folder, options); }),
    ...lenses(),
    ...profiling(),
    command('extension.js-debug.npmScript', debugScript),
    command('extension.node-debug.npmScript', debugScript),
    command('extension.pickNodeProcess', pickProcess),
    command('extension.js-debug.attachNodeProcess', async () => {
      const processId = await pickProcess();
      if (processId) await attach({ processId }, settings().get('pickAndAttachOptions'));
    }),
    command('extension.js-debug.toggleSkippingFile', toggleSkipping),
    command('extension.js-debug.setAutoAttachVariables', address => autoAttach(context.environmentVariableCollection, address)),
    command('extension.js-debug.clearAutoAttachVariables', () => context.environmentVariableCollection.clear()),
    command('extension.js-debug.autoAttachToProcess', program => attach(program)),
    { dispose() { for (const debug of [...running]) debug.finish(); } },
  );
}
