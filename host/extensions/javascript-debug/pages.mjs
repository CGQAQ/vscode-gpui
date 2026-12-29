// A session with a browser: how it starts, which pages belong to it, and how it
// ends. It has the same parts as the session with a program.
import { connect } from 'node:net';
import { dirname, join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { findBrowser, freeProfile, kindOfBrowser, nameOfBrowser, startBrowser } from './browser.mjs';
import { connectBrowser, Shared } from './channel.mjs';
import { filterOf, KINDS, Page, title } from './page.mjs';
import { isInner } from './web.mjs';

const simple = address => {
  const text = address.toLowerCase().replace(/^[a-z][\w+.-]*:\/\/\/?/, '').replace(/#.*$/, '');
  return text.replace(/\/$/, '');
};

/** Whether an address fits a filter, where a star stands for any text. */
export function fits(filter, address) {
  if (!filter) return true;
  const text = simple(filter).replace(/[\\^$.+?()[\]{}|]/g, '\\$&').replace(/\*/g, '.*');
  return new RegExp(`^${text}$`).test(simple(address)) || new RegExp(`^${text}$`).test(simple(address).replace(/\?.*$/, ''));
}

/** Waits until something answers at an address. */
async function answers(address, end) {
  const { hostname, port, protocol } = new URL(address);
  for (;;) {
    const open = await new Promise(done => {
      const socket = connect({ host: hostname.replace(/^\[|\]$/g, ''), port: Number(port) || (protocol === 'https:' ? 443 : 80) }, () => { socket.destroy(); done(true); });
      socket.on('error', () => done(false));
    });
    if (open || Date.now() > end) return open;
    await wait(200);
  }
}

export class Pages {
  #shared; #browser; #known = new Map(); #first; #main;

  constructor(debug) {
    this.debug = debug;
    this.name = nameOfBrowser(kindOfBrowser(debug.config.type));
  }

  get config() { return this.debug.config; }

  /** The page is in a tab of the app itself. */
  get isTab() { return kindOfBrowser(this.config.type) === 'editor-browser'; }

  /** No program of a terminal belongs to it. */
  knows() { return false; }

  /** The page that the configuration wants to see. */
  #address() {
    const { url, file } = this.config;
    if (file) return pathToFileURL(file).href;
    return url ? /^[a-z][\w+.-]*:/i.test(url) && !/^[\w.-]+:\d+/.test(url) ? url : 'http://' + url : 'about:blank';
  }

  #use(shared) {
    const { debug } = this, { root } = this.#shared = shared;
    this.#first = Promise.withResolvers();
    root.on('Target.attachedToTarget', event => void this.attached(event));
    root.on('Target.detachedFromTarget', ({ sessionId }) => this.detached(sessionId));
    root.on('Target.targetInfoChanged', ({ targetInfo }) => {
      const target = this.#known.get(targetInfo.targetId);
      if (target) target.info = { ...targetInfo, title: target.info.title };
    });
    root.on('end', () => {
      this.#known.clear();
      if (this.config.request === 'attach' && !this.again && !this.over && !debug.targets.size) void this.gone();
    });
    return root;
  }

  async launch() {
    const { config, debug } = this, { timeout = 10000 } = config, address = this.#address();
    if (config.server) {
      this.server = await debug.host.server?.(config.server);
      if (/^https?:/.test(address) && !await answers(address, Date.now() + timeout)) throw new Error(`The server didn't answer at ${address}.`);
    }
    if (this.isTab) return this.#open(address);
    const env = { ...process.env }, cwd = config.cwd ?? (config.webRoot || dirname(config.file ?? '.'));
    for (const name of Object.keys(env)) if (/^(CODE_GPUI_|ELECTRON_RUN_AS_NODE$|NODE_OPTIONS$)/.test(name)) delete env[name];
    for (const [name, value] of Object.entries(config.env ?? {})) {
      if (value === null) delete env[name];
      else env[name] = String(value);
    }
    const program = findBrowser(kindOfBrowser(config.type), config.runtimeExecutable ?? undefined, { env, cwd });
    const args = (config.runtimeArgs ?? []).map(String), headless = args.some(arg => /^--headless\b/.test(arg));
    const { userDataDir = true } = config, own = args.some(arg => arg.startsWith('--user-data-dir'));
    // Browsers don't let anybody debug the profile that a person uses.
    const profile = own || userDataDir === false ? undefined
      : typeof userDataDir === 'string' ? { path: userDataDir, free() {} }
      : freeProfile(join(debug.host.storage ?? cwd, `${kindOfBrowser(config.type)}${headless ? '-headless' : ''}`));
    const browser = this.#browser = startBrowser(program, { args, profile: profile?.path, port: config.port, defaults: config.includeDefaultArgs !== false, env, cwd });
    void browser.ended.then(({ error }) => {
      profile?.free();
      if (error) debug.output({ category: 'stderr', output: error.message + '\n' });
      this.#first?.reject(new Error(`${this.name} ended before it showed a page. Another one may be running with the same profile.`));
      if (browser === this.#browser && !this.again) debug.finish();
    });
    const root = this.#use(browser.shared);
    this.#first.promise.catch(() => {});
    await root.call('Target.setDiscoverTargets', { discover: true });
    // The other kinds come with their pages.
    await root.call('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: !config.noDebug, flatten: true, filter: filterOf(['page', 'shared_worker', 'service_worker']) });
    const page = await Promise.race([this.#first.promise, wait(timeout, undefined, { ref: false })]);
    if (!page) throw new Error(`${this.name} didn't show a page.`);
    this.#main = page;
    await this.#show(page.channel, address);
  }

  /** Opens a tab of the app. Its page loads when the debugger is there. */
  async #open(address) {
    const isFile = /^file:/i.test(address), tab = await this.debug.host.tabs().open(isFile ? address : 'about:blank');
    const page = this.#main = await this.#join(tab);
    if (!isFile) return this.#show(page.channel, address);
    page.leave?.();
    await page.channel.tell('Page.reload');
  }

  /** Connects to a tab of the app. */
  async #join(tab) {
    const { debug, config } = this, shared = new Shared(text => void session.send(JSON.parse(text)));
    const session = await debug.host.tabs().attach(tab, {
      tell: message => shared.receive(message),
      over: () => {
        shared.end();
        // Nothing else says that this page has gone.
        if (config.noDebug) debug.finish();
      },
    });
    shared.close = () => {
      session.stop();
      shared.end();
    };
    const root = this.#use(shared);
    this.#first.promise.catch(() => {});
    const { targetInfos: [{ targetId }] } = await root.call('Target.getTargets');
    void root.tell('Target.attachToTarget', { targetId, flatten: true });
    const page = await Promise.race([this.#first.promise, wait(config.timeout ?? 10000, undefined, { ref: false })]);
    if (!page) throw new Error("The browser tab didn't answer.");
    return page;
  }

  async #show(channel, url) {
    const said = await Promise.race([channel.call('Page.navigate', { url }), wait(2000, {}, { ref: false })]);
    if (said.errorText && said.errorText !== 'net::ERR_ABORTED') this.debug.output({ category: 'stderr', output: `${this.name} couldn't open ${url} (${said.errorText})\n` });
  }

  async attach() {
    if (this.isTab) {
      const tab = await this.debug.host.tab(this.config.urlFilter || this.config.url);
      return tab ? void await this.#join(tab) : this.debug.finish();
    }
    const { config, debug } = this, { address = 'localhost', port = 9222, timeout = 10000, urlFilter, targetSelection, remoteHostHeader } = config;
    const end = Date.now() + timeout, place = `${address}:${port}`;
    let shared, problem;
    while (!shared) {
      try {
        shared = await connectBrowser(address, Number(port), { header: remoteHostHeader });
      } catch (error) {
        problem = error;
        if (Date.now() > end || this.over) throw new Error(`Cannot connect to the target at ${place}: ${problem.message || problem.code}`);
        await wait(200);
      }
    }
    const root = this.#use(shared), wanted = new Set();
    const consider = ({ targetId, type, url }) => {
      if (type !== 'page' || wanted.has(targetId) || /^(devtools|chrome-extension):/.test(url) || !fits(urlFilter ?? config.url, url)) return;
      wanted.add(targetId);
      void root.tell('Target.attachToTarget', { targetId, flatten: true });
    };
    if (targetSelection === 'pick') {
      const { targetInfos } = await root.call('Target.getTargets');
      const pages = targetInfos.filter(({ type, url }) => type === 'page' && !/^devtools:/.test(url) && fits(urlFilter ?? config.url, url));
      const chosen = pages.length > 1 ? await debug.host.pick?.(pages.map(info => ({ label: title(info), description: info.url, id: info.targetId }))) : pages[0]?.targetId;
      if (!chosen) throw new Error(pages.length ? 'No page was chosen.' : `No page is open at ${place}.`);
      await root.call('Target.setDiscoverTargets', { discover: true });
      void root.tell('Target.attachToTarget', { targetId: chosen, flatten: true });
    } else {
      root.on('Target.targetCreated', ({ targetInfo }) => consider(targetInfo));
      root.on('Target.targetInfoChanged', ({ targetInfo }) => consider(targetInfo));
      root.on('Target.targetDestroyed', ({ targetId }) => wanted.delete(targetId));
      await root.call('Target.setDiscoverTargets', { discover: true });
    }
    this.#first.promise.catch(() => {});
    const page = await Promise.race([this.#first.promise, wait(Math.max(end - Date.now(), 1000), undefined, { ref: false })]);
    if (!page && !config.restart) throw new Error(`No page at ${place} fits ${urlFilter ?? config.url ?? 'the configuration'}.`);
  }

  /** The browser has something new that can be debugged. */
  async attached({ sessionId, targetInfo }, parent) {
    const { config, debug } = this, { type, targetId } = targetInfo, channel = this.#shared.thread(sessionId);
    channel.close = () => {
      void (parent?.channel ?? this.#shared.root).tell('Target.detachFromTarget', { sessionId });
      channel.end();
    };
    if (!KINDS.includes(type) || (type !== 'page' && isInner(targetInfo.url)) || this.#known.has(targetId) || (config.noDebug && this.#main)) {
      await channel.tell('Runtime.runIfWaitingForDebugger');
      return channel.close();
    }
    if (config.noDebug) return this.#first.resolve({ channel });
    this.#known.set(targetId, undefined);
    channel.on('end', () => this.#known.delete(targetId));
    const page = await debug.join(channel, { info: targetInfo, parent, name: title(targetInfo) }, Page);
    if (this.#known.has(targetId)) this.#known.set(targetId, page);
    if (type === 'page') this.#first.resolve(page);
  }

  detached(sessionId) { this.#shared.find(sessionId)?.end(); }

  /** A thread without a parent has ended. */
  async gone() {
    const { config, debug } = this;
    if (this.again || this.over || [...debug.targets].some(({ isPage }) => isPage)) return;
    if (config.request !== 'attach' || !config.restart) return debug.finish();
    if (!this.#shared.root.ended) return;
    const { delay = 1000, maxAttempts = Infinity } = config.restart === true ? {} : config.restart;
    for (let i = 0; i < maxAttempts && !this.over; i++) {
      await wait(delay);
      if (this.over) return;
      config.timeout = 0;
      try { return await this.attach(); } catch { /* It isn't back yet. */ }
    }
    debug.finish();
  }

  /** Loads the pages again. The browser and its tabs stay. */
  async restart(config) {
    const { debug } = this;
    Object.assign(this.config, config && { ...config, __workspace: this.config.__workspace });
    const pages = this.config.request === 'attach' ? [...debug.targets].filter(({ isPage }) => isPage) : [this.#main].filter(page => page && !page.channel.ended);
    if (!pages.length) {
      this.again = true;
      await this.#browser?.shared.close();
      this.again = false;
      return this.config.request === 'attach' ? this.attach() : this.launch();
    }
    await Promise.all(pages.map(async page => {
      const { channel } = page, address = page === this.#main ? this.#address() : undefined;
      const { targetInfo } = await channel.tell('Target.getTargetInfo') ?? {};
      page.leave?.();
      // The browser ends the scripts of a page that loads again, also one that is paused.
      const isHere = !address || targetInfo?.url === URL.parse(address)?.href;
      // A tab with a file never goes elsewhere.
      if (isHere || (this.isTab && /^file:/i.test(address))) return channel.tell('Page.reload');
      if (page.paused) await page.go('resume');
      await this.#show(channel, address);
    }));
  }

  async end() {
    const { config, debug } = this;
    if (config.request === 'attach') return debug.detach();
    this.server?.stop();
    // The tab stays, as somebody may still read the page.
    if (this.isTab) return debug.detach();
    if (config.cleanUp === 'onlyTab' && this.#main?.info) return void await this.#shared.root.tell('Target.closeTarget', { targetId: this.#main.info.targetId });
    await this.#browser?.shared.close();
  }

  dispose() {
    this.over = true;
    this.server?.stop();
    if (this.config.request === 'attach' || this.isTab) this.#shared?.close();
    else if (this.config.cleanUp !== 'onlyTab') void this.#browser?.shared.close();
  }
}
