// A page, a frame of another site in it, or one of its workers.
import { setTimeout as wait } from 'node:timers/promises';
import { Target } from './target.mjs';

/** What a browser can have that runs the code of a page. */
export const KINDS = ['page', 'iframe', 'worker', 'shared_worker', 'service_worker'];
export const filterOf = kinds => kinds.map(type => ({ type }));

const LEVELS = { error: 'stderr', warning: 'stderr' };

/** What a list shows for a page or a worker. */
export function title({ type, title, url }) {
  const file = URL.parse(url)?.pathname.split('/').findLast(Boolean);
  switch (type) {
    case 'page': return title || url || 'about:blank';
    case 'iframe': return title && title !== url ? title : url;
    case 'service_worker': return `Service Worker ${file ?? ''}`.trim();
    default: return `Worker ${title && title !== url ? title : file ?? ''}`.trim();
  }
}

export class Page extends Target {
  page = true;
  /** The start of a new document, for which the old one goes on without stops. */
  #leaving = false; #document = 0; #contexts = new Map();

  /** A worker that a page has told of answers only when it may run. It gets everything at once. */
  get hurried() { return this.info.type === 'service_worker' && Boolean(this.parent); }

  get isPage() { return this.info.type === 'page'; }

  /** The debugger has asked for another document. */
  leave() { this.#leaving = true; }

  get place() { return this.#leaving ? undefined : this.#document; }

  listen() {
    const { channel, debug, info } = this;
    const main = info.type === 'page' || info.type === 'iframe';
    channel.on('Runtime.executionContextCreated', ({ context: { id, auxData } }) => {
      this.#contexts.set(id, auxData);
      if (auxData?.isDefault && (!main || auxData.frameId === info.targetId)) this.context = id;
    });
    channel.on('Runtime.executionContextDestroyed', ({ executionContextId }) => {
      const gone = this.#contexts.get(executionContextId);
      this.#contexts.delete(executionContextId);
      // A frame of the same site has gone, and the page has not.
      if (main && gone?.isDefault) this.#clear(script => script.contextId === executionContextId);
    });
    channel.on('Runtime.executionContextsCleared', () => {
      this.#contexts.clear();
      this.#document++;
      this.#leaving = false;
      this.#clear(() => true);
    });
    channel.on('Page.domContentEventFired', () => void this.#loaded());
    channel.on('Target.attachedToTarget', event => debug.program.attached(event, this));
    channel.on('Target.detachedFromTarget', ({ sessionId }) => debug.program.detached(sessionId));
    channel.on('Inspector.targetCrashed', () => debug.output({ category: 'stderr', output: `The page has crashed: ${this.name}\n` }));
    channel.on('Log.entryAdded', ({ entry }) => this.later(() => this.#log(entry)));
  }

  /** Asks a page for its title, which the browser tells late or never. */
  async rename() {
    const { info, channel } = this;
    if (info.type !== 'page' && info.type !== 'iframe') return;
    const ask = channel.tell('Runtime.evaluate', { expression: '[document.title, location.href]', returnByValue: true, silent: true });
    const { result } = await Promise.race([ask, wait(300, undefined, { ref: false })]) ?? {};
    if (!Array.isArray(result?.value)) return;
    const [name, url] = result.value;
    this.name = title(this.info = { ...info, title: name, url });
  }

  /** The page has loaded, so the list of threads can have its title. */
  async #loaded() {
    const { name } = this;
    await this.rename();
    if (name !== this.name) this.debug.event('thread', { reason: 'started', threadId: this.id });
  }

  #clear(fits) {
    const old = new Map([...this.scripts].filter(([, script]) => fits(script)));
    if (!old.size) return;
    this.later(() => {
      for (const [id, script] of old) if (this.scripts.get(id) === script) this.scripts.delete(id);
      this.debug.breakpoints.cleared(this, old);
      for (const script of old.values()) this.debug.unload(script);
    });
  }

  /** What the browser itself says, such as that a file is missing. */
  async #log({ source, level, text, url, lineNumber, stackTrace }) {
    // Nobody asked for a picture of the page.
    if (level === 'verbose' || source === 'violation' || /\/favicon\.ico$/.test(url)) return;
    const { debug } = this;
    const place = await debug.console.place(this, stackTrace) ?? (url && lineNumber !== undefined && debug.sources.pathOf(url)
      ? { source: { path: debug.sources.pathOf(url), name: url.split('/').pop() }, line: lineNumber + 1, column: 1 } : {});
    debug.output({ category: LEVELS[level] ?? 'console', output: `${text}${url ? ` (${url})` : ''}\n`, ...place });
  }

  enable() {
    const { channel, debug, info } = this, main = info.type === 'page' || info.type === 'iframe';
    return Promise.all([
      channel.tell('Log.enable'),
      main && channel.tell('Page.enable'),
      debug.config.disableNetworkCache !== false && channel.tell('Network.enable', { maxTotalBufferSize: 0, maxResourceBufferSize: 0 }).then(() => channel.tell('Network.setCacheDisabled', { cacheDisabled: true })),
    ]);
  }

  async follow() {
    // The browser itself tells of the other kinds if the debugger has started it.
    const { config, program } = this.debug;
    const kinds = config.request === 'attach' || program.isTab ? KINDS : ['iframe', 'worker'];
    await this.channel.tell('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true, filter: filterOf(kinds) });
  }

  /** The text of a page that has scripts inside. */
  async pageOf({ url, frameId = this.info.targetId }) {
    const { content, base64Encoded } = await this.channel.call('Page.getResourceContent', { frameId, url });
    return base64Encoded ? Buffer.from(content, 'base64').toString() : content;
  }

  /** Gets a file as the page itself would, with its cookies. */
  async fetch(url) {
    const { channel, info, parent } = this;
    const frameId = info.type === 'page' || info.type === 'iframe' ? info.targetId : undefined;
    let resource;
    try {
      ({ resource } = await channel.call('Network.loadNetworkResource', { frameId, url, options: { disableCache: true, includeCredentials: true } }));
    } catch (error) {
      // Not every kind of worker can do this.
      if (parent) return parent.fetch(url);
      throw error;
    }
    if (!resource.success) throw new Error(resource.httpStatusCode ? `The server answered with ${resource.httpStatusCode}` : resource.netErrorName ?? 'It did not load');
    const parts = [];
    for (;;) {
      const { data, base64Encoded, eof } = await channel.call('IO.read', { handle: resource.stream });
      parts.push(Buffer.from(data, base64Encoded ? 'base64' : 'utf8'));
      if (eof) break;
    }
    void channel.tell('IO.close', { handle: resource.stream });
    return Buffer.concat(parts).toString();
  }
}
