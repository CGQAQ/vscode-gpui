import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { match } from 'vs/base/common/glob.js';
import { URI } from 'vs/base/common/uri.js';
import { createReader } from './browser-reader.mjs';
import { createLines, createSession } from './browser-tools.mjs';
import { targetColumn } from './tabs.mjs';

function browserUrl(value) {
  if (value === '' || value === 'about:blank') return 'about:blank';
  if (typeof value !== 'string' || !value.isWellFormed() || /[\\\p{C}\p{Zl}\p{Zp}]/u.test(value)) return;
  const authority = /^https?:\/\/([^/?#]+)/i.exec(value)?.[1];
  if (!authority || /[@\s]/.test(authority)) return;
  const url = URL.parse(value);
  if (url?.hostname && !url.username && !url.password) return url.href;
}

// Whether a tab can be used again. The filter is an address in which every
// part can be a pattern.
function fits(filter, address) {
  const wanted = URI.parse(filter), uri = URI.parse(address);
  // Without a scheme an address gets that of files.
  if (filter.startsWith(wanted.scheme + ':') && wanted.scheme !== uri.scheme) return false;
  if (wanted.authority && !match(wanted.authority, uri.authority)) return false;
  if (wanted.path && !match(wanted.path, uri.path)) return false;
  const query = new URLSearchParams(uri.query);
  return [...new URLSearchParams(wanted.query)].every(([key, value]) => match(value, query.get(key) ?? ''));
}

export function createBrowserTabs({ ext, request, send }) {
  const api = ext.ExtHostBrowsers;
  const tabs = new Map(), sessions = new Map(), retired = new Set();
  const lines = createLines({ request, send });
  let active, sequence = 0, attached = 0, stopped = false;
  // With those that extensions don't get, such as files.
  let shown = [];

  function requireTab(id) {
    const tab = tabs.get(id);
    if (!tab || stopped) throw new Error('Browser tab is closed');
    return tab;
  }

  const place = { viewColumn: undefined, preserveFocus: true, inactive: false };

  /** What a session or the debugger does with tabs. The user has agreed to that, or started it. */
  const own = {
    async open(url, options = place) {
      const reply = await request({ type: 'browserTab', op: 'open', url, ...options, own: true });
      if (!reply.ok || !reply.value?.id) throw new Error('The browser tab was not opened.');
      return { title: '', ...reply.value };
    },
    async act(op, id) {
      const reply = await request({ type: 'browserTab', op, id });
      if (!reply.ok) throw new Error('The browser tab is not available.');
    },
  };
  const acts = {
    async open(value) {
      const url = browserUrl(value);
      if (!url) throw new Error('Expected an HTTP(S) URL without credentials or about:blank');
      return own.open(url);
    },
    focus: id => own.act('focus', id),
    close: id => own.act('close', id),
  };

  /** Reads a page for a session. The page tells the readers apart by a number. */
  function read(id, tell) {
    const tab = requireTab(id);
    const reader = createReader({ tab, number: ++attached, origin: new URL(tab.dto.url).origin, request, tell });
    tab.readers.add(reader);
    return { ...reader, close(gone) { tab.readers.delete(reader); reader.close(gone); } };
  }

  function closeSession(id) {
    const session = sessions.get(id);
    if (!session) return;
    sessions.delete(id);
    session.reader.close(tabs.get(session.tab.dto.id) !== session.tab);
    session.tools.stop();
    return api.$onCDPSessionClosed(id);
  }

  // The native snapshot precedes every open/close reply. It also covers
  // changes made by the user and by the page itself, independently of RPCs.
  async function sync(snapshot) {
    if (stopped || !Array.isArray(snapshot.tabs)) return;
    shown = snapshot.tabs.map(({ id, url, title }) => ({ id, url, title, isActive: id === snapshot.active }));
    const next = new Map(), loads = new Map();
    for (const row of snapshot.tabs) {
      const id = row?.id, url = browserUrl(row?.url);
      if (!url || typeof id !== 'string' || !id || retired.has(id) || typeof row.title !== 'string') continue;
      next.set(id, { id, url, title: row.title });
      loads.set(id, row.loads);
    }
    const events = [];
    for (const [id, tab] of tabs) {
      if (next.has(id)) continue;
      tabs.delete(id);
      // An old BrowserTab object retains just its ID, so it must never be
      // able to attach to a later browser with a recycled native identifier.
      retired.add(id);
      tab.approval.dispose(true);
      // A session goes on with the other tabs that it has opened.
      for (const [key, session] of sessions) if (session.tools.has(id) && !session.tools.closed(id)) events.push(closeSession(key));
      for (const reader of tab.readers) reader.close(true);
      events.push(api.$onDidCloseBrowserTab(id));
    }
    for (const [id, dto] of next) {
      const tab = tabs.get(id);
      if (!tab) {
        tabs.set(id, {
          dto, opened: ++sequence, navigation: 1, loads: loads.get(id), approval: new CancellationTokenSource(), readers: new Set(),
        });
        events.push(api.$onDidOpenBrowserTab(dto));
        continue;
      }
      const navigated = tab.dto.url !== dto.url;
      if (navigated || tab.dto.title !== dto.title) {
        tab.dto = dto;
        events.push(api.$onDidChangeBrowserTabState(dto));
        for (const { tools } of sessions.values()) tools.changed(dto);
      }
      if (navigated) {
        tab.navigation++;
        tab.approval.dispose(true);
        tab.approval = new CancellationTokenSource();
        for (const reader of tab.readers) events.push(reader.navigated());
      }
      if (tab.loads !== loads.get(id)) {
        tab.loads = loads.get(id);
        for (const reader of tab.readers) events.push(reader.loaded());
      }
    }
    const focused = tabs.has(snapshot.active) ? snapshot.active : undefined;
    if (active !== focused) {
      active = focused;
      events.push(api.$onDidChangeActiveBrowserTab(active));
    }
    await Promise.all(events);
  }

  return {
    sync,
    toolsSaid: lines.hear,
    /** The debugger gets tabs without a question, and also those with files. */
    debugger: {
      tabs: () => shown,
      open: url => own.open(url, { ...place, preserveFocus: false }),
      close: acts.close,
      /** `tell` gets the messages, and `over` runs when no tab is left. */
      async attach(tab, { tell, over }) {
        const reply = await request({ type: 'browserTab', op: 'attach', id: tab.id, own: true });
        if (!reply.ok) throw new Error('The browser tab has closed.');
        if (reply.value !== 'tools') throw new Error('Browser tabs can only be debugged on Windows and Linux.');
        const session = createSession({ first: tab, tabs: acts, lines, tell, over });
        await session.start();
        return session;
      },
    },
    /** Opens a tab for a URL or for options with one. Tells whether the user agreed. */
    async open(target) {
      const { url = 'about:blank', openToSide, reuseUrlFilter } = typeof target === 'string' ? { url: target } : target;
      const reuse = typeof reuseUrlFilter === 'string'
        ? [...tabs.values()].find(tab => fits(reuseUrlFilter, tab.dto.url))?.dto.id : undefined;
      if (reuse && !target.url) return (await request({ type: 'browserTab', op: 'focus', id: reuse })).ok;
      const address = browserUrl(url);
      if (!address) throw new Error('Expected an HTTP(S) URL without credentials or about:blank');
      const reply = await request({
        type: 'browserTab', op: 'open', url: address, viewColumn: targetColumn(-1),
        preserveFocus: false, inactive: false, reuse, side: openToSide === true || undefined,
      });
      return reply.ok && !stopped;
    },
    service: {
      async $openBrowserTab(value, viewColumn, options) {
        const url = browserUrl(value);
        if (!url) throw new Error('Expected an HTTP(S) URL without credentials or about:blank');
        const before = sequence;
        const reply = await request({
          type: 'browserTab', op: 'open', url, viewColumn: targetColumn(viewColumn),
          preserveFocus: options?.preserveFocus === true, inactive: options?.inactive === true,
        });
        const tab = tabs.get(reply.value?.id);
        if (!reply.ok || !tab || tab.opened <= before || stopped) throw new Error('Browser tab was not opened');
        // The reply can be older than a navigation already sent by the view.
        return tab.dto;
      },
      async $closeBrowserTab(id) {
        requireTab(id);
        const reply = await request({ type: 'browserTab', op: 'close', id });
        if (!reply.ok || reply.value !== true || tabs.has(id)) throw new Error('Browser tab was not closed');
      },
      async $startCDPSession(sessionId, id) {
        const tab = requireTab(id);
        const token = tab.approval.token;
        const reply = await request({ type: 'browserTab', op: 'attach', id }, token);
        if (!reply.ok || !reply.value || token.isCancellationRequested ||
            stopped || tabs.get(id) !== tab || sessions.has(sessionId)) {
          throw new Error('Browser session was not approved or the page changed');
        }
        // A navigation cancels the approval, so this is the address the user saw.
        const tell = message => api.$onCDPSessionMessage(sessionId, message);
        const tools = createSession({
          first: tab.dto, tabs: acts, lines: reply.value === 'tools' ? lines : undefined, read, tell,
          over: () => void closeSession(sessionId),
        });
        const session = { tab, tools, reader: read(id, tell) };
        sessions.set(sessionId, session);
        try {
          await tools.start();
        } catch (error) {
          sessions.delete(sessionId);
          session.reader.close();
          tools.stop();
          throw error;
        }
        if (sessions.get(sessionId) !== session) throw new Error('Session is closed');
      },
      $closeCDPSession: closeSession,
      async $sendCDPMessage(sessionId, message) {
        const session = sessions.get(sessionId);
        if (!session) throw new Error('Session is closed');
        if (!Number.isSafeInteger(message?.id)) throw new Error('Expected an integer CDP request ID');
        // A browser has no page of its own, but this one also answers for the first.
        if (message.sessionId !== undefined || /^(Browser|Target)\./.test(message.method)) return session.tools.send(message);
        const { answer, later } = await session.reader.handle(message.method, message.params);
        if (sessions.get(sessionId) !== session) throw new Error('Session is closed');
        await api.$onCDPSessionMessage(sessionId, { id: message.id, ...answer });
        later();
      },
    },
    async shutdown() {
      stopped = true;
      for (const tab of tabs.values()) tab.approval.dispose(true);
      tabs.clear();
      await Promise.allSettled([...sessions.keys()].map(closeSession));
      lines.close();
    },
  };
}
