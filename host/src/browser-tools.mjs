// Sessions with the developer tools of browser tabs. VS Code's own proxy speaks
// with the client as a browser would. Behind it, every session with a page has
// a connection of its own, which the window relays.
import { Emitter } from 'vs/base/common/event.js';
import { generateUuid } from 'vs/base/common/uuid.js';
import { CDPBrowserProxy } from 'vs/platform/browserView/common/cdp/proxy.js';
import { CDPError, CDPErrorCode, CDPServerError } from 'vs/platform/browserView/common/cdp/types.js';

const DISCOVERED = new Set(['Target.targetInfoChanged', 'Target.targetCreated', 'Target.targetDestroyed']);

/** The connections that the window relays, by their numbers. */
export function createLines({ request, send }) {
  const lines = new Map();
  let last = 0;
  return {
    /** Connects to the page of a tab. `hear` gets its events, and `ended` runs when it is gone. */
    async open(id, { hear, ended }) {
      const number = ++last, waits = new Map();
      let calls = 0;
      const line = {
        hear(message) {
          if (!message) return line.end(true);
          if (message.id === undefined) return hear(message);
          const wait = waits.get(message.id);
          waits.delete(message.id);
          const { error, result } = message;
          if (error) wait?.reject(new CDPError(error.message, error.code ?? CDPErrorCode.ServerError));
          else wait?.resolve(result ?? {});
        },
        call(method, params, sessionId) {
          if (!lines.has(number)) return Promise.reject(new CDPServerError('The page has closed.'));
          const { promise, ...wait } = Promise.withResolvers();
          waits.set(++calls, wait);
          send({ type: 'browserTools', line: number, message: { id: calls, method, params, sessionId } });
          return promise;
        },
        end(gone) {
          if (!lines.delete(number)) return;
          if (!gone) send({ type: 'browserTools', line: number });
          for (const { reject } of waits.values()) reject(new CDPServerError('The page has closed.'));
          waits.clear();
          ended(gone);
        },
      };
      lines.set(number, line);
      const reply = await request({ type: 'browserTab', op: 'tools', id, line: number });
      if (reply.ok) return line;
      line.end(true);
      throw new CDPServerError('The developer tools of this tab are not available.');
    },
    hear({ line, message }) { lines.get(line)?.hear(message); },
    close() { for (const line of [...lines.values()]) line.end(true); },
  };
}

/** A session of the client with a page or with something in it. */
class Connection {
  #event = new Emitter(); #close = new Emitter(); #over = false;
  onEvent = this.#event.event;
  onClose = this.#close.event;

  constructor({ sessionId, parentSessionId, targetId, call, leave }) {
    Object.assign(this, { sessionId, parentSessionId, targetId, sendCommand: (method, params) => call(method, params) });
    this.leave = leave;
  }

  tell(event) { if (!this.#over) this.#event.fire(event); }

  dispose() { this.end(this.leave); }

  /** It is over, and nobody has to be told. */
  end(leave) {
    if (this.#over) return;
    this.#over = true;
    leave?.();
    this.#close.fire();
    this.#event.dispose();
    this.#close.dispose();
  }
}

/** Something that can be debugged: the page of a tab, a frame of another site in it, or a worker. */
class Target {
  #created = new Emitter(); #changed = new Emitter(); #close = new Emitter();
  onSessionCreated = this.#created.event;
  onTargetInfoChanged = this.#changed.event;
  onClose = this.#close.event;
  sessions = new Map();

  constructor(targetInfo, attach) {
    this.targetInfo = targetInfo;
    this.attach = attach;
  }

  notifySessionCreated(session, waitingForDebugger, requesterSessionId) {
    if (this.sessions.has(session.sessionId)) return;
    this.sessions.set(session.sessionId, session);
    session.onClose(() => this.sessions.delete(session.sessionId));
    this.#created.fire({ session, waitingForDebugger, requesterSessionId });
  }

  change(info) {
    const next = { ...this.targetInfo, ...info };
    if (next.url === this.targetInfo.url && next.title === this.targetInfo.title) return;
    this.targetInfo = next;
    this.#changed.fire(next);
  }

  close() {
    this.#close.fire();
    for (const emitter of [this.#created, this.#changed, this.#close]) emitter.dispose();
  }

  dispose() { for (const session of [...this.sessions.values()]) session.dispose(); }
}

/**
 * A session with a tab. `tell` gets the messages for the client. `tabs` opens,
 * shows and closes tabs. Without `lines`, `read` makes a reader for a page.
 * `over` runs when the last page has gone.
 */
export function createSession({ first, tabs, lines, read, tell, over }) {
  // Pages by the tabs that have them, and everything by its name in the browser.
  const pages = new Map(), targets = new Map();
  let stopped = false, version;

  function register(target) {
    targets.set(target.targetInfo.targetId, target);
    proxy.registerTarget(target);
  }

  function lose(target) {
    if (targets.get(target.targetInfo.targetId) === target) targets.delete(target.targetInfo.targetId);
    target.close();
  }

  /** Connects to a page, and follows what comes with it. */
  async function attach(tab, target, requester) {
    const children = new Map(), { targetId } = target.targetInfo;
    let page;
    const end = connection => {
      for (const child of children.values()) if (child.parentSessionId === connection.sessionId) end(child);
      children.delete(connection.sessionId);
      connection.end();
      const own = targets.get(connection.targetId);
      if (own && own !== target && !own.sessions.size) lose(own);
    };
    const hear = ({ method, params, sessionId }) => {
      const from = sessionId ? children.get(sessionId) : page;
      if (!from) return;
      if (DISCOVERED.has(method)) return;
      if (method === 'Target.attachedToTarget') {
        const { sessionId, targetInfo, waitingForDebugger } = params;
        // The first connection to a worker is also the one that a client gets who asks for it.
        let own = targets.get(targetInfo.targetId);
        if (!own) {
          const met = Promise.withResolvers();
          own = new Target(targetInfo, async () => own.sessions.values().next().value ?? met.promise);
          own.onSessionCreated(({ session }) => met.resolve(session));
          register(own);
        }
        const child = new Connection({
          sessionId, parentSessionId: from.sessionId, targetId: targetInfo.targetId,
          call: (method, params) => line.call(method, params, sessionId),
          leave: () => void from.sendCommand('Target.detachFromTarget', { sessionId }).catch(() => {}),
        });
        children.set(sessionId, child);
        proxy.notifySessionCreated(child, waitingForDebugger);
      } else if (method === 'Target.detachedFromTarget') {
        const child = children.get(params.sessionId);
        if (child) end(child);
      } else from.tell({ method, params });
    };
    const line = await lines.open(tab.id, { hear, ended(gone) {
      if (page) end(page);
      if (gone && !stopped && pages.has(tab.id) && !closed(tab.id)) over();
    } });
    page = new Connection({
      sessionId: generateUuid(), targetId,
      call: (method, params) => method === 'Page.bringToFront' ? tabs.focus(tab.id).then(() => ({})) : line.call(method, params),
      leave: () => line.end(),
    });
    if (stopped) {
      page.dispose();
      throw new CDPServerError('The session is closed.');
    }
    target.notifySessionCreated(page, false, requester);
    return page;
  }

  /** The same for a page that can only be read. */
  async function look(tab, target, requester) {
    const reader = read(tab.id, event => page.tell(event));
    const page = new Connection({
      sessionId: generateUuid(), targetId: tab.id,
      async call(method, params) {
        const { answer: { result, error }, later } = await reader.handle(method, params);
        // What comes after the answer must not be there before it.
        setImmediate(later);
        if (error) throw new CDPError(error.message, error.code);
        return result;
      },
      leave: () => reader.close(),
    });
    target.notifySessionCreated(page, false, requester);
    return page;
  }

  /** Tells whether other tabs are left. */
  function closed(id) {
    const target = pages.get(id);
    if (target) {
      pages.delete(id);
      target.dispose();
      lose(target);
    }
    return pages.size > 0;
  }

  async function meet(tab) {
    let info = { targetId: tab.id, type: 'page', title: tab.title, url: tab.url, attached: true, canAccessOpener: false };
    if (lines) {
      // The page knows its own name, which its frames have, too.
      const line = await lines.open(tab.id, { hear() {}, ended() {} });
      try {
        const { targetInfo } = await line.call('Target.getTargetInfo', {});
        info = { ...targetInfo, title: tab.title, attached: true };
        version ??= await line.call('Browser.getVersion', {}).catch(() => undefined);
      } finally {
        line.end();
      }
    }
    if (stopped) throw new CDPServerError('The session is closed.');
    info.vscodeBrowserViewId = tab.id;
    const target = new Target(info, requester => (lines ? attach : look)(tab, target, requester));
    target.tab = tab.id;
    pages.set(tab.id, target);
    return target;
  }

  const proxy = new CDPBrowserProxy({
    targetInfo: { targetId: 'browser-' + generateUuid(), type: 'browser', title: 'Code GPUI', url: '', attached: true, canAccessOpener: false },
    getVersion: () => version ?? { protocolVersion: '1.3', product: 'Code GPUI', revision: '', userAgent: '', jsVersion: '' },
    getWindowForTarget: () => ({ windowId: 1, bounds: { left: 0, top: 0, width: 1024, height: 768, windowState: 'normal' } }),
    async createTarget(url) {
      const target = await meet(await tabs.open(url));
      targets.set(target.targetInfo.targetId, target);
      return target;
    },
    activateTarget: async target => { if (target.tab) await tabs.focus(target.tab); return {}; },
    async closeTarget(target) {
      if (!target.tab) throw new CDPServerError('Only tabs can be closed.');
      await tabs.close(target.tab);
      return true;
    },
    getBrowserContexts: () => [...new Set([...pages.values()].map(target => target.targetInfo.browserContextId).filter(Boolean))],
    async createBrowserContext() { throw new CDPServerError('Browser tabs of a session share their storage.'); },
    async disposeBrowserContext() { throw new CDPServerError('Browser tabs of a session share their storage.'); },
  });
  const listener = proxy.onMessage(tell);

  return {
    async start() { register(await meet(first)); },
    send: message => proxy.sendMessage(message),
    /** What the window says about a tab. */
    changed({ id, url, title }) { pages.get(id)?.change({ url, title }); },
    has: id => pages.has(id),
    closed,
    stop() {
      if (stopped) return;
      stopped = true;
      listener.dispose();
      for (const target of [...targets.values(), ...pages.values()]) target.dispose();
      proxy.dispose();
    },
  };
}
