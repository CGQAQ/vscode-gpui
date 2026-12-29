// What a session can do with a page that has no developer tools for others. No
// raw command, expression or address reaches the page. Reload and focus are
// fixed actions of the window, and the rest are typed queries that only read.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CDPErrorCode } from 'vs/platform/browserView/common/cdp/types.js';
import { forgetDom, handleDom, isDomMethod } from './browser-dom.mjs';

const failure = (code, message) => ({ error: { code, message } });
const invalid = () => failure(CDPErrorCode.InvalidParams, 'Unsupported parameters for this tab.');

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

/** `number` tells the readers of a page apart, and `tell` gets the events. */
export function createReader({ tab, number, origin, request, tell }) {
  const session = {
    tab, number, origin, turns: 0, pageEvents: false,
    dom: { events: false, whitespace: false }, source: new CancellationTokenSource(),
  };
  const isOver = () => session.source.token.isCancellationRequested;

  async function handle(method, params) {
    if (!params || typeof params !== 'object' || Array.isArray(params)) return invalid();
    if (isDomMethod(method)) return handleDom(session, method, params, { request, failure, invalid });
    const keys = Object.keys(params);
    switch (method) {
      case 'Target.setAutoAttach':
        // Workers and frames of other sites are out of reach.
        return { result: {} };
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
        const reply = await request({ type: 'browserTab', op, id: tab.dto.id }, session.source.token);
        return reply.ok && reply.value === true ? { result: {} }
          : failure(CDPErrorCode.ServerError, 'The browser action was declined or unavailable.');
      }
      default:
        return failure(CDPErrorCode.MethodNotFound, 'Unsupported CDP method for this browser tab.');
    }
  }

  return {
    /** The answer. What a request changes is told before it, or with `later` after it. */
    async handle(method, params = {}) {
      const { events = [], after, ...answer } = await handle(method, params);
      for (const event of events) if (!isOver()) await tell(event);
      return { answer, later: () => { after?.(async event => { if (!isOver()) await tell(event); }).catch(() => {}); } };
    },
    /** The page has another address. */
    navigated: () => session.pageEvents && !isOver()
      ? tell({ method: 'Page.frameNavigated', params: { frame: frame(tab), type: 'Navigation' } }) : undefined,
    /** Node IDs from an earlier document fail on their own. Clients have to ask for the new one, even at the same address. */
    loaded: () => session.dom.events && !isOver() ? tell({ method: 'DOM.documentUpdated', params: {} }) : undefined,
    /** `gone` says that the tab has closed. */
    close(gone) {
      if (isOver()) return;
      if (!gone) forgetDom(session, request);
      session.source.dispose(true);
    },
  };
}
