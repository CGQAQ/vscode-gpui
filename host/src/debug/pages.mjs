// Which sessions of the debugger for pages start without a question.
import { isDeepStrictEqual } from 'node:util';

const PAGES = ['chrome', 'pwa-chrome', 'msedge', 'pwa-msedge'];

/** Whether a configuration only shows a page of this computer in a browser. It has nothing else that starts a program. */
export function showsPage(config) {
  if (!config || typeof config !== 'object' || !PAGES.includes(config.type) || config.request !== 'launch' || typeof config.url !== 'string') return false;
  const plain = ['type', 'request', 'name', 'url', 'webRoot', '_debugServerReadySessionId'];
  return Object.keys(config).every(key => plain.includes(key)) &&
    /^https?:\/\/(localhost|127(\.\d{1,3}){3}|\[::1\])(:\d+)?([/?#]|$)/i.test(config.url);
}

/** Whether the configuration of a page has this one for its server. The user has chosen both. */
export function isServerOf(page, config) {
  const server = PAGES.includes(page?.type) && page.request === 'launch' ? page.server : undefined;
  if (!server || typeof server !== 'object' || !config || typeof config !== 'object') return false;
  const type = server.command ? 'node-terminal' : 'node', given = { ...server, type, request: 'launch' };
  return Object.entries(config).every(([key, value]) => key in given ? isDeepStrictEqual(value, given[key]) : ['name', 'cwd', '__server'].includes(key))
    && Object.keys(given).every(key => key in config);
}
