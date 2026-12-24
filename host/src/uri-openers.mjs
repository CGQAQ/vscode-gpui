import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { ExternalUriOpenerPriority as Priority } from 'vs/editor/common/languages.js';
import { testUrlMatchesGlob } from 'vs/platform/url/common/urlGlob.js';

function webLink(resource, original) {
  const uri = URI.revive(resource);
  if (!['https', 'http'].includes(uri?.scheme) || !uri.authority ||
      /[@\\/?#\s\x00-\x1f]/.test(uri.authority)) return;
  // encodeURI also escapes IPv6 host brackets. Preserve the authority.
  const address = uri.toString(true);
  const start = uri.scheme.length + 3 + uri.authority.length;
  const url = original && URI.parse(original, true).toString() === uri.toString()
    ? original : address.slice(0, start) + encodeURI(address.slice(start));
  const parsed = URL.parse(url);
  if (!parsed || parsed.protocol !== uri.scheme + ':' || parsed.username || parsed.password) return;
  return { uri, url, hostname: parsed.hostname };
}

// Local hosts can expose web URLs directly. A wildcard listener is a
// bind address, so return a loopback address usable by a browser instead.
// No remote tunnel or OS callback handler exists for files/custom schemes.
export function asExternalUri(resource) {
  const link = webLink(resource);
  if (!link) throw new Error('Cannot resolve this URI for an external application');
  const { uri, hostname } = link;
  if (hostname !== '0.0.0.0' && hostname !== '[::]') return uri;
  const loopback = hostname === '[::]' ? '[::1]' : '127.0.0.1';
  const port = uri.authority.match(/:\d+$/)?.[0] ?? '';
  return uri.with({ authority: loopback + port });
}

// Browser tabs open links, too. VS Code has the first name for that. The
// Simple Browser hands everything over to them.
const tabs = 'workbench.integratedBrowser', names = [tabs, 'simpleBrowser.open'];
// Linux has no browser tabs.
export const hasTabs = process.platform !== 'linux';
const local = /^(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\])$/;

function editorTarget(uri, virtual) {
  if (uri?.scheme === 'file') {
    return !uri.authority && uri.path.startsWith('/') && !/^\/[\\/]/.test(uri.path) && !uri.path.includes('\0');
  }
  return !!uri && !/^(?:command|https?|javascript|data)$/i.test(uri.scheme) && virtual.supports(uri.scheme);
}

export function createUriOpeners({ ext, activate, request, configuration, ui, docs, browsers, execute, log }) {
  const openers = new Map(hasTabs ? [[tabs, { id: tabs, schemes: new Set(['http', 'https']), label: 'Open in Integrated Browser' }]] : []);
  const setting = key => {
    const { defaults, userLocal, workspace } = configuration;
    return defaults.merge(userLocal, workspace).getValue(key);
  };
  let pending;
  function cancel() {
    pending?.source.cancel();
    pending = undefined;
  }

  function requested(candidates, uri, preferred) {
    if (candidates.has(preferred)) return candidates.get(preferred);
    for (const [pattern, name] of Object.entries(setting('workbench.externalUriOpeners') ?? {})) {
      const id = names.includes(name) ? tabs : name;
      if (testUrlMatchesGlob(uri, pattern)) {
        if (id === 'default') return 'default';
        if (candidates.has(id)) return candidates.get(id);
      }
    }
  }

  async function match(opener, uri, token) {
    if (opener.id === tabs) {
      const here = setting('workbench.browser.openLocalhostLinks') && local.test(URL.parse(uri.toString(true))?.hostname);
      return { opener, priority: here ? Priority.Preferred : Priority.Option };
    }
    try {
      const result = await ext.ExtHostUriOpeners.$canOpenUri(opener.id, uri, token);
      const priority = typeof result === 'number' ? result : result.priority;
      const target = result?.targetUri ? URI.revive(result.targetUri) : undefined;
      return { opener, priority, target };
    } catch (error) {
      if (!token.isCancellationRequested) log('External URI opener ' + opener.id + ': ' + error.message);
    }
  }

  async function open(resource, original, options = {}, parentToken) {
    // Extensions handle these links, and the user confirms them.
    if (resource?.scheme === 'code-gpui' && !parentToken?.isCancellationRequested) return ui.openExternal(resource);
    const link = webLink(resource, original);
    if (!link || parentToken?.isCancellationRequested) return false;
    const { uri, url } = link;
    const fallback = () => ui.openExternal(uri, url, options.clicked);
    const preferred = options.allowContributedOpeners;
    if (!preferred || preferred === 'default') return fallback();

    cancel();
    const source = new CancellationTokenSource(parentToken);
    const token = source.token;
    const current = pending = { source };
    try {
      await raceCancellation(activate('onOpenExternalUri:' + uri.scheme), token);
      if (token.isCancellationRequested) return false;
      const candidates = current.candidates = new Map([...openers].filter(([, p]) => p.schemes.has(uri.scheme)));
      if (!candidates.size) return fallback();
      const wanted = requested(candidates, uri, preferred);
      if (wanted === 'default') return fallback();
      const probes = (wanted ? [wanted] : [...candidates.values()]).map(p => match(p, uri, token));
      const matches = await raceTimeout(raceCancellation(Promise.all(probes), token), 10000, () => source.cancel());
      if (!matches || token.isCancellationRequested) return false;
      const ranked = matches.filter(m => m && (wanted ||
        [Priority.Option, Priority.Default, Priority.Preferred].includes(m.priority)))
        .sort((a, b) => b.priority - a.priority);
      if (!ranked.length || (!wanted && ranked[0].priority === Priority.Option)) return fallback();
      const defaults = ranked.filter(m => m.priority === Priority.Default);
      const openTab = () => browsers.open({ url: asExternalUri(uri).toString(true), openToSide: options.openToSide });
      const choices = ranked[0].priority === Priority.Preferred || defaults.length < 2 ? ranked.slice(0, 1) : ranked;
      // Nothing opens in a tab without a question of its own.
      if (choices.length === 1 && choices[0].opener.id === tabs) return await openTab();
      // Keep the existing browser consent boundary. Even a preferred extension
      // must be chosen before receiving openExternalUri or opening its target.
      const items = choices.map(({ opener, target }, handle) => ({
        handle, label: opener.label, description: opener.owner, detail: target?.toString(),
      }));
      items.push({ handle: choices.length, label: 'Open in Default Browser' });
      const reply = await request({ type: 'pick', title: 'Open Link', placeholder: url, items }, token);
      if (!reply.ok || token.isCancellationRequested || !Number.isSafeInteger(reply.value)) return false;
      if (reply.value === choices.length) return fallback();
      const choice = choices[reply.value];
      if (!choice || openers.get(choice.opener.id) !== choice.opener) return false;
      if (choice.opener.id === tabs) return await openTab();
      const viewColumn = options.openToSide ? -2 : -1;
      if (choice.target) {
        if (!editorTarget(choice.target, docs.virtual)) return false;
        const opened = await execute('vscode.open', [choice.target, [viewColumn, { pinned: false }]]);
        return !!opened;
      }
      await raceCancellation(ext.ExtHostUriOpeners.$openUri(choice.opener.id,
        { sourceUri: uri, resolvedUri: uri, viewColumn }, token), token);
      return !token.isCancellationRequested;
    } finally {
      if (current === pending) pending = undefined;
      source.dispose();
    }
  }

  return {
    open, shutdown: cancel,
    service: {
      $registerUriOpener(id, schemes, extensionId, label) {
        if (openers.has(id)) throw new Error('External URI opener already registered: ' + id);
        if (typeof id !== 'string' || !id || typeof label !== 'string' || !Array.isArray(schemes)) return;
        openers.set(id, { id, schemes: new Set(schemes), owner: extensionId.value, label });
      },
      $unregisterUriOpener(id) {
        if (pending?.candidates?.has(id)) cancel();
        openers.delete(id);
      },
    },
  };
}
