import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CDPErrorCode } from 'vs/platform/browserView/common/cdp/types.js';
import { handleDom, isDomMethod } from './browser-dom.mjs';
import { targetColumn } from './tabs.mjs';

function browserUrl(value) {
  if (value === 'about:blank') return value;
  if (typeof value !== 'string' || !value.isWellFormed() || /[\\\p{C}\p{Zl}\p{Zp}]/u.test(value)) return;
  const authority = /^https?:\/\/([^/?#]+)/i.exec(value)?.[1];
  if (!authority || /[@\s]/.test(authority)) return;
  const url = URL.parse(value);
  if (url?.hostname && !url.username && !url.password) return url.href;
}

// Only facts available from the approved native view are exposed. The IDs
// name one page and its top-level navigation, never a system browser target.
function frame(tab) {
  const { id, url } = tab.dto;
  const address = new URL(url);
  return {
    id, loaderId: id + ':' + tab.navigation, securityOrigin: address.origin,
    url: url.split('#', 1)[0], urlFragment: address.hash || undefined,
  };
}

function targetInfo({ id, url, title }) {
  return { type: 'page', targetId: id, title, url, attached: true, canAccessOpener: false };
}

const failure = (code, message) => ({ error: { code, message } });
const invalid = () => failure(CDPErrorCode.InvalidParams, 'Unsupported parameters for this tab.');
const unavailable = () => failure(CDPErrorCode.ServerError, 'Target is outside this session.');

function matches(filter) {
  if (filter === undefined) return true;
  if (!Array.isArray(filter) || filter.some(f => !f || typeof f !== 'object' || Array.isArray(f) ||
      Object.keys(f).some(k => k !== 'type' && k !== 'exclude') ||
      (f.type !== undefined && typeof f.type !== 'string') ||
      (f.exclude !== undefined && typeof f.exclude !== 'boolean'))) return;
  const first = filter.find(f => f.type === undefined || f.type === 'page');
  return !!first && !first.exclude;
}

// No raw CDP command, expression or navigation reaches the OS view. Reload
// and focus are fixed native actions. DOM methods become typed, read-only
// queries for the site the user approved.
async function handleMessage(session, { method, params = {}, sessionId }, request) {
  if (sessionId !== undefined) return unavailable();
  if (!params || typeof params !== 'object' || Array.isArray(params)) return invalid();
  const keys = Object.keys(params);
  const { tab } = session;
  const { id } = tab.dto;
  if (isDomMethod(method)) return handleDom(session, method, params, { request, failure, invalid });
  switch (method) {
    case 'Target.getTargets': {
      if (keys.some(key => key !== 'filter')) return invalid();
      const include = matches(params.filter);
      if (include === undefined) return invalid();
      return { result: { targetInfos: include ? [targetInfo(tab.dto)] : [] } };
    }
    case 'Target.getTargetInfo':
      if (keys.some(key => key !== 'targetId')) return invalid();
      if (params.targetId !== undefined && params.targetId !== id) return unavailable();
      return { result: { targetInfo: targetInfo(tab.dto) } };
    case 'Page.getFrameTree':
      if (keys.length) return invalid();
      return { result: { frameTree: { frame: frame(tab) } } };
    case 'Page.enable':
    case 'Page.disable':
      if (keys.length) return invalid();
      session.pageEvents = method === 'Page.enable';
      return { result: {} };
    case 'Page.reload':
    case 'Page.bringToFront': {
      if (keys.length) return invalid();
      const op = method === 'Page.reload' ? 'reload' : 'focus';
      const reply = await request({ type: 'browserTab', op, id }, session.source.token);
      return reply.ok && reply.value === true ? { result: {} }
        : failure(CDPErrorCode.ServerError, 'The browser action was declined or unavailable.');
    }
    default:
      return failure(CDPErrorCode.MethodNotFound, 'Unsupported CDP method for this browser tab.');
  }
}

export function createBrowserTabs({ ext, request }) {
  const api = ext.ExtHostBrowsers;
  const tabs = new Map(), sessions = new Map(), retired = new Set();
  let active, sequence = 0, stopped = false;

  function requireTab(id) {
    const tab = tabs.get(id);
    if (!tab || stopped) throw new Error('Browser tab is closed');
    return tab;
  }

  function closeSession(id) {
    const session = sessions.get(id);
    if (!session) return;
    sessions.delete(id);
    session.source.dispose(true);
    return api.$onCDPSessionClosed(id);
  }

  // The native snapshot precedes every open/close reply. It also covers
  // changes made by the user and by the page itself, independently of RPCs.
  async function sync(snapshot) {
    if (stopped || !Array.isArray(snapshot.tabs)) return;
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
      for (const [key, session] of sessions) if (session.tab === tab) events.push(closeSession(key));
      events.push(api.$onDidCloseBrowserTab(id));
    }
    for (const [id, dto] of next) {
      const tab = tabs.get(id);
      if (!tab) {
        tabs.set(id, {
          dto, opened: ++sequence, navigation: 1, loads: loads.get(id), approval: new CancellationTokenSource(),
        });
        events.push(api.$onDidOpenBrowserTab(dto));
        continue;
      }
      const notify = (wants, message) => {
        for (const [key, session] of sessions) {
          if (session.tab === tab && wants(session)) events.push(api.$onCDPSessionMessage(key, message()));
        }
      };
      const navigated = tab.dto.url !== dto.url;
      if (navigated || tab.dto.title !== dto.title) {
        tab.dto = dto;
        events.push(api.$onDidChangeBrowserTabState(dto));
      }
      if (navigated) {
        tab.navigation++;
        tab.approval.dispose(true);
        tab.approval = new CancellationTokenSource();
        notify(s => s.pageEvents, () => ({
          method: 'Page.frameNavigated', params: { frame: frame(tab), type: 'Navigation' },
        }));
      }
      // Node IDs from an earlier document fail on their own. Tell clients to
      // ask for the new document even if its address did not change.
      if (tab.loads !== loads.get(id)) {
        tab.loads = loads.get(id);
        notify(s => s.dom.events, () => ({ method: 'DOM.documentUpdated', params: {} }));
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
    /** The command that opens a tab, with a URL or with options. */
    async open(target) {
      const { url, openToSide } = typeof target === 'string' ? { url: target } : target;
      // The user can say no, which is not an error.
      await this.service.$openBrowserTab(url, openToSide ? -2 : -1).catch(error => {
        if (!browserUrl(url)) throw error;
      });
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
        if (!reply.ok || reply.value !== true || token.isCancellationRequested ||
            stopped || tabs.get(id) !== tab || sessions.has(sessionId)) {
          throw new Error('Browser session was not approved or the page changed');
        }
        // A navigation cancels the approval, so this is the address the user saw.
        sessions.set(sessionId, {
          tab, origin: new URL(tab.dto.url).origin, pageEvents: false,
          dom: { events: false, whitespace: false }, source: new CancellationTokenSource(),
        });
      },
      $closeCDPSession: closeSession,
      async $sendCDPMessage(sessionId, message) {
        const session = sessions.get(sessionId);
        if (!session) throw new Error('Session is closed');
        if (!Number.isSafeInteger(message?.id)) throw new Error('Expected an integer CDP request ID');
        const { events = [], ...response } = await handleMessage(session, message, request);
        if (sessions.get(sessionId) !== session) throw new Error('Session is closed');
        for (const event of events) await api.$onCDPSessionMessage(sessionId, event);
        await api.$onCDPSessionMessage(sessionId, { id: message.id, ...response });
      },
    },
    async shutdown() {
      stopped = true;
      for (const tab of tabs.values()) tab.approval.dispose(true);
      tabs.clear();
      await Promise.allSettled([...sessions.keys()].map(closeSession));
    },
  };
}
