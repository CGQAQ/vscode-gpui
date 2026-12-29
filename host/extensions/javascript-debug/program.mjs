// The programs of one debugging session: how they start, how the debugger
// reaches them, and how they end.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, delimiter, dirname, extname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { connect, listen } from './channel.mjs';
import { matcher, slashes } from './glob.mjs';
import { BOOTLOADER, end, findProgram, listenFor, newAddress, readEnvironment, start, variable, variables, words } from './launch.mjs';
import { SourceMap } from './source-map.mjs';
import { Sources } from './sources.mjs';
import { Webviews } from './webviews.mjs';
import { addressIn, isSameWindow, isWindow, sharedEnvironment, windowArguments } from './window.mjs';

// What Node says itself about its inspector.
const CHATTER = /^(Debugger (listening on|attached|ending on)|For help, see: https:\/\/nodejs\.org|Waiting for the debugger to disconnect|Starting inspector on)/;

const isFile = path => { try { return statSync(path).isFile(); } catch { return false; } };

/** The file that Node starts for a name without an ending. */
const mainFile = path => [path, ...['.js', '.cjs', '.mjs', '.json', '/index.js'].map(ending => path + ending)].find(isFile) ?? path;

/** The JavaScript that was made of a file, among those that patterns name. */
function builtFile(program, globs) {
  const fits = matcher(globs), key = Sources.key(program);
  const roots = new Set(globs.filter(glob => !glob.startsWith('!')).map(glob => slashes(glob).replace(/\/[^/]*[*{?[].*$/, '')));
  let left = 20000;
  for (const root of roots) {
    let entries = [];
    try { entries = readdirSync(root, { recursive: true, withFileTypes: true }); } catch { /* Nothing has been built yet. */ }
    for (const entry of entries) {
      const path = join(entry.parentPath, entry.name);
      if (!entry.isFile() || !/\.[cm]?js$/.test(path) || !fits(path) || !left--) continue;
      if (basename(path).replace(/\..*$/, '') !== basename(program).replace(/\..*$/, '')) continue;
      const [, name] = /\/\/[#@] sourceMappingURL=(\S+)\s*$/.exec(readFileSync(path, 'utf8')) ?? [];
      if (!name || name.startsWith('data:') || !isFile(resolve(dirname(path), name))) continue;
      const map = new SourceMap(JSON.parse(readFileSync(resolve(dirname(path), name), 'utf8')));
      if (map.sources.some(source => Sources.key(resolve(dirname(path), dirname(name), source.name)) === key)) return path;
    }
  }
}

/** The folder of a version of Node that nvm, nvs or fnm has installed. */
function versionFolder(version, env) {
  const wanted = version.replace(/^v/, '');
  const roots = [
    [env.NVM_DIR ?? join(homedir(), '.nvm'), 'versions/node', 'bin'], [variable(env, 'NVM_HOME'), '', ''], [variable(env, 'NVS_HOME'), 'node', process.platform === 'win32' ? process.arch : process.arch + '/bin'],
    [env.FNM_DIR ?? join(homedir(), '.local/share/fnm'), 'node-versions', process.platform === 'win32' ? 'installation' : 'installation/bin'],
  ];
  for (const [root, inner, last] of roots) {
    if (!root || !existsSync(join(root, inner))) continue;
    const found = readdirSync(join(root, inner)).filter(name => /^v?\d/.test(name) && (name.replace(/^v/, '') + '.').startsWith(wanted + '.'))
      .sort((a, b) => b.localeCompare(a, undefined, { numeric: true }))[0];
    if (found) return join(root, inner, found, last);
  }
  throw new Error(`Node.js version '${version}' not installed using version manager nvm, nvs or fnm`);
}

/** A word of a command as the user reads it. Files in the folder have short names. */
function shown(word, cwd) {
  const short = relative(cwd ?? '.', word), inside = isAbsolute(word) && short && !short.startsWith('..') && !isAbsolute(short);
  const text = inside ? '.' + sep + short : word;
  return /[\s"]/.test(text) || !text ? `"${text.replaceAll('"', '\\"')}"` : text;
}

export class Program {
  #server; #child; #terminal; #exit; #came = false; #passing = new Map(); #timer; #closing = false; #webviews;

  constructor(debug) {
    this.debug = debug;
  }

  get config() { return this.debug.config; }

  /** Whether a program with this number belongs to the session. */
  knows(pid) {
    return [...this.debug.targets].some(target => target.pid === pid) || [...this.#passing.values()].includes(pid);
  }

  /** The variables that the configuration adds, `null` for those that it takes away. */
  #environment() {
    const { envFile, env = {}, runtimeVersion } = this.config;
    const own = Object.assign({}, ...[envFile ?? []].flat().map(readEnvironment), env);
    if (runtimeVersion && runtimeVersion !== 'default') {
      const all = { ...process.env, ...own }, name = Object.keys(all).findLast(name => name.toUpperCase() === 'PATH') ?? 'PATH';
      own[name] = versionFolder(String(runtimeVersion), all) + delimiter + (all[name] ?? '');
    }
    return own;
  }

  async #listen() {
    this.#server = await listenFor(newAddress(), about => this.#found(about), (about, socket) => {
      this.#came = true;
      this.#passing.set(socket, about.pid);
      socket.on('close', () => {
        this.#passing.delete(socket);
        this.#maybeDone();
      });
    });
    return variables(this.#server.address, { existing: this.debug.config.env?.NODE_OPTIONS ?? process.env.NODE_OPTIONS, follow: true, once: this.config.autoAttachChildProcesses === false });
  }

  async #found(about) {
    const { stopOnEntry } = this.config;
    const first = !this.#came;
    this.#came = true;
    if (first && stopOnEntry) about.entry = typeof stopOnEntry === 'string' ? stopOnEntry : about.script && mainFile(about.script);
    await this.debug.meet(about);
  }

  async launch() {
    const { config } = this;
    const { program, args = [], runtimeExecutable, runtimeArgs = [], cwd, console: place = 'internalConsole', noDebug, attachSimplePort } = config;
    const own = this.#environment(), isApp = isWindow(config);
    if (!noDebug && !attachSimplePort && !isApp) Object.assign(own, await this.#listen());
    let script = program && mainFile(resolve(cwd, program));
    if (script && /\.[cm]?tsx?$/.test(script) && config.outFiles?.length) script = builtFile(script, config.outFiles) ?? script;
    if (script && !existsSync(script)) throw new Error(`Cannot find the program ${script}.`);
    const given = typeof args === 'string' ? words(args) : args.map(String);
    const list = [...runtimeArgs, ...script ? [script] : [], ...isApp ? windowArguments(given, config) : given];
    if (isApp) for (const [name, value] of Object.entries(sharedEnvironment())) own[name] ??= value;
    const env = { ...process.env };
    for (const name of Object.keys(env)) if (/^(CODE_GPUI_|ELECTRON_RUN_AS_NODE$)/.test(name) && !(name in own)) delete env[name];
    for (const [name, value] of Object.entries(own)) {
      const known = process.platform === 'win32' ? Object.keys(env).find(key => key.toUpperCase() === name.toUpperCase()) ?? name : name;
      if (value === null) delete env[known];
      else env[known] = String(value);
    }
    const name = runtimeExecutable || 'node', file = findProgram(name, env, cwd);
    if (!file && isApp) throw new Error(`Cannot find the app at ${name}.`);
    if (!file) throw new Error(`Can't find Node.js binary "${name}": path does not exist. Make sure Node.js is installed and in your PATH, or set the "runtimeExecutable" in your launch.json`);
    if (place === 'internalConsole' || isApp) this.#spawn(file, list, { cwd, env, shows: isApp });
    else {
      const texts = Object.fromEntries(Object.entries(own).map(([name, value]) => [name, value === null ? null : String(value)]));
      const { processId } = await this.debug.ask('runInTerminal', { kind: place === 'externalTerminal' ? 'external' : 'integrated', title: config.name ?? 'Node.js', cwd, args: [file, ...list], env: texts });
      this.pid = processId;
      if (noDebug) return this.debug.finish();
    }
    if (attachSimplePort) await this.#port('127.0.0.1', attachSimplePort);
  }

  #spawn(file, args, options) {
    const { debug } = this, { outputCapture, noDebug } = this.config;
    debug.output({ category: 'console', output: [file, ...args].map(word => shown(word, options.cwd)).join(' ') + '\n' });
    const child = this.#child = start(file, args, options);
    const all = outputCapture === 'std' || noDebug, isApp = isWindow(this.config);
    this.#closing = false;
    const webviews = this.#webviews = isApp && !noDebug && this.config.debugWebviews ? this.#follow(child) : undefined;
    let kept = '';
    const lines = (stream, use, take = text => text) => {
      let rest = '';
      stream.setEncoding('utf8').on('data', all => {
        const text = take(all);
        if (!text) return;
        const rows = (rest + text).split(/(?<=\n)/);
        // A question has no end of the line. It shows at once.
        rest = rows.length && CHATTER.test(rows.at(-1)) && !rows.at(-1).endsWith('\n') ? rows.pop() : '';
        if (isApp) for (const row of rows) void this.#extensions(addressIn(row));
        const said = rows.filter(row => !CHATTER.test(row)).join('');
        if (said) use(said);
      });
    };
    lines(child.stdout, output => { if (all) debug.output({ category: 'stdout', output }); }, webviews && (text => webviews.take(text)));
    lines(child.stderr, output => {
      if (all) debug.output({ category: 'stderr', output });
      else kept = (kept + output).slice(-20000);
    });
    child.stdin.on('error', () => {});
    child.on('error', error => {
      debug.output({ category: 'stderr', output: error.message + '\n' });
      debug.finish();
    });
    this.#exit = new Promise(done => child.on('close', (code, signal) => {
      webviews?.dispose();
      if (child !== this.#child) return done();
      // Without an exception, only the stream says what went wrong.
      const last = async () => {
        for (let i = 0; i < 40 && debug.targets.size; i++) await wait(50);
        if (code && !all && kept && !debug.console.failed && !(isApp && this.#came)) debug.output({ category: 'stderr', output: kept });
        if (code || signal) debug.output({ category: 'console', output: `Process exited with ${code === null ? 'signal ' + signal : 'code ' + code}\n` });
        if (!this.again) {
          debug.event('exited', { exitCode: code ?? 1 });
          debug.finish();
        }
        done();
      };
      void last();
    }));
  }

  /** Asks a window for the pages of its extensions. */
  #follow(child) {
    if (process.platform !== 'darwin') return new Webviews(this.debug, line => child.stdin.write(line));
    this.debug.output({ category: 'console', output: 'Webviews can only be debugged on Windows and Linux.\n' });
  }

  /** A page of an extension has something new that can be debugged. */
  attached(event, parent) { this.#webviews?.attached(event, parent); }

  detached(sessionId) { this.#webviews?.detached(sessionId); }

  /** The extensions of a window run in another program each time that it loads. */
  async #extensions(address) {
    if (!address || this.over) return;
    try {
      await this.#reach(address, { name: 'Extension Host' });
    } catch (error) {
      if (!this.#closing && !this.over) this.debug.output({ category: 'stderr', output: `Cannot reach the extensions. ${error.message}\n` });
    }
  }

  /** A window that a debugger holds hears nothing, so let it go first. */
  async #tell(word) {
    await this.debug.detach();
    this.#child.stdin.write(word + '\n');
  }

  /** A terminal where every program is debugged. */
  async terminal() {
    const { config } = this, own = { ...this.#environment(), ...config.noDebug ? {} : await this.#listen() };
    this.#terminal = await this.debug.host.terminal({ config, env: own });
    void this.#terminal.closed.then(() => this.debug.finish());
  }

  async attach() {
    const { config } = this;
    if (config.__program) {
      const about = this.debug.host.take(config.__program);
      if (!about) throw new Error('The program has ended.');
      this.#came = true;
      try {
        // Somebody has chosen it from the list of all programs.
        if (about.program.processId) await this.#process(about.program.processId);
        else await this.debug.meet(about.program);
      } finally {
        about.done();
      }
      return;
    }
    if (config.websocketAddress) return this.#reach(config.websocketAddress);
    if (config.processId !== undefined && config.processId !== '') return this.#process(config.processId);
    return this.#port(config.address ?? 'localhost', config.port ?? 9229);
  }

  /** A program by its number, with the port of its inspector if that isn't the usual one. */
  async #process(id) {
    const [, pid, port = 9229] = /^(\d+)(?::(\d+))?$/.exec(String(id)) ?? [];
    if (!pid) throw new Error(`Attach to process: '${id}' doesn't look like a process id.`);
    try {
      // Node opens its inspector when somebody asks for it.
      process._debugProcess(Number(pid));
    } catch (error) {
      throw new Error(`Attach to process: cannot enable debug mode for process '${pid}' (${error.message}).`);
    }
    return this.#port('127.0.0.1', Number(port), Number(pid));
  }

  async #port(host, port, pid) {
    const { timeout = 10000, remoteHostHeader } = this.config, end = Date.now() + timeout;
    let problem;
    for (;;) {
      try {
        const [row] = await listen(host, Number(port), { timeout: 2000, header: remoteHostHeader });
        if (!row) throw new Error('No program is there.');
        return await this.#reach(row.address, { port, pid, script: row.url });
      } catch (error) {
        if (error.final) throw error;
        problem = error;
      }
      if (Date.now() > end || this.over) break;
      await wait(200);
    }
    throw new Error(`Could not connect to debug target at http://${host}:${port}: ${problem.message || problem.code}`);
  }

  async #reach(address, about = {}) {
    const { config, debug } = this, channel = await connect(address);
    const local = /^ws:\/\/(localhost|127\.0\.0\.1|\[::1])[:/]/.test(address) && !config.remoteRoot;
    if (local) {
      const { result } = await channel.tell('Runtime.evaluate', { expression: 'typeof process === "object" ? process.pid : undefined', returnByValue: true }) ?? {};
      if (about.pid && result?.value !== about.pid) {
        channel.close();
        throw Object.assign(new Error(`Another program than ${about.pid} uses the port ${about.port}.`), { final: true });
      }
      about.pid = result?.value;
      const settle = async () => {
        if (config.sourceMaps !== false) {
          await channel.tell('Runtime.evaluate', { expression: `(process.getBuiltinModule?.('module') ?? process.mainModule.require('module')).createRequire(${JSON.stringify(BOOTLOADER)})(${JSON.stringify(BOOTLOADER)}).watch()` });
        }
        if (config.autoAttachChildProcesses !== false && !config.attachSimplePort) {
          // The programs that it starts from now on have the same variables.
          const own = await this.#listen();
          await channel.tell('Runtime.evaluate', { expression: `(vars => {
            const now = process.env.NODE_OPTIONS || '';
            vars.NODE_OPTIONS = now.includes(${JSON.stringify(BOOTLOADER)}) ? now : now + ' ' + vars.NODE_OPTIONS;
            Object.assign(process.env, vars);
          })(${JSON.stringify(own)})` });
        }
      };
      // One that waits for its start has nothing to change yet.
      if (about.pid) await settle();
      else about.settle = settle;
    }
    this.#came = true;
    await debug.join(channel, about);
  }

  /** A thread without a parent has ended. */
  async gone() {
    const { config, debug } = this;
    if (this.again || this.over) return;
    if (config.request === 'attach' && config.restart && !config.__program && !debug.targets.size) {
      const { delay = 1000, maxAttempts = Infinity } = config.restart === true ? {} : config.restart;
      for (let i = 0; i < maxAttempts && !this.over; i++) {
        await wait(delay);
        if (this.over) return;
        this.#server?.close();
        config.timeout = 0;
        try { return await this.attach(); } catch { /* It isn't back yet. */ }
      }
      return debug.finish();
    }
    this.#maybeDone();
  }

  /** A program in a terminal has no end that the debugger hears of. Its last thread is it. */
  #maybeDone() {
    if (this.#child || this.again || !this.#came || (this.#terminal && !this.config.command)) return;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      if (!this.debug.targets.size && !this.#passing.size) this.debug.finish();
    }, this.config.request === 'attach' ? 0 : 500);
  }

  async restart(config) {
    const { debug } = this;
    if (isWindow(this.config) && this.#child?.exitCode === null && isSameWindow(this.config, config ?? this.config)) return this.#tell('reload');
    this.again = true;
    if (this.config.request === 'attach') await debug.detach();
    else await this.end();
    await this.#exit;
    for (let i = 0; i < 40 && debug.targets.size; i++) await wait(50);
    this.#server?.close();
    this.#terminal?.close();
    this.#child = this.#terminal = undefined;
    this.#came = false;
    this.again = false;
    Object.assign(this.config, config && { ...config, __workspace: this.config.__workspace });
    if (this.config.request === 'attach') await this.attach();
    else if (this.config.type === 'node-terminal') await this.terminal();
    else await this.launch();
  }

  /** Ends the programs as the configuration wants it. */
  async end() {
    const { killBehavior = 'forceful' } = this.config;
    if (isWindow(this.config) && this.#child && !this.#closing) {
      // It may ask about a text that is not saved. The next time it has to go.
      this.#closing = true;
      return this.#child.exitCode === null ? this.#tell('close') : undefined;
    }
    if (killBehavior === 'none') return this.debug.detach();
    const gently = killBehavior === 'polite';
    const pids = [this.#child?.pid, ...this.#passing.values(), ...[...this.debug.targets].filter(target => !target.parent).map(target => target.pid)];
    for (const pid of new Set(pids)) end(pid, gently);
    this.#terminal?.close();
    // Something else must have been started if nothing has come yet.
    if (!this.#child && !this.#came && !this.again) this.debug.finish();
  }

  dispose() {
    this.over = true;
    this.#webviews?.dispose();
    clearTimeout(this.#timer);
    this.#server?.close();
  }
}
