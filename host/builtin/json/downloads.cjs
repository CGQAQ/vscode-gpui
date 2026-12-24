// Schemas that the worker can't read itself: from the web, and from places
// that extensions add. They stay in memory until something changes.
const v = require('vscode');
const createCache = require('./cache.cjs');
const trusted = require('./trusted.cjs');

const enabled = 'json.schemaDownload.enable';
const most = 16 * 1024 * 1024;
// VS Code's numbers. The service for JSON adds them to its own one.
const codes = { workspace: 1, location: 2, document: 3, disabled: 4, web: 5 };
const statuses = {
  400: 'Bad request. The request cannot be fulfilled due to bad syntax',
  401: 'Unauthorized. The server is refusing to respond',
  403: 'Forbidden. The server is refusing to respond',
  404: 'Not Found. The requested location could not be found',
  407: 'Proxy Authentication Required. The client must first authenticate itself with the proxy',
  408: 'Request Timeout. The server timed out waiting for the request',
  410: 'Gone. The requested page is no longer available',
  500: 'Internal Server Error',
  503: 'Service Unavailable. The server is currently unavailable (overloaded or down)',
};
// The tests must not depend on what others have on the web.
const onlyLocal = process.env.CODE_GPUI_NO_INTERNET === '1';
const reachable = url => !onlyLocal || trusted.local.test(url.host);
const failure = (code, message) => Object.assign(new Error(message), { code });

async function body(response) {
  const parts = [];
  let size = 0;
  for await (const part of response.body ?? []) {
    size += part.length;
    if (size > most) throw new Error('A schema can have up to 16 MB');
    parts.push(part);
  }
  return Buffer.concat(parts).toString('utf8');
}

async function ask(address, etag) {
  const signal = AbortSignal.timeout(60_000);
  const headers = { 'User-Agent': `${v.env.appName} (${v.env.appHost})`, ...etag && { 'If-None-Match': etag } };
  let url = address;
  for (let hops = 0; ; hops++) {
    if (!reachable(new URL(url))) throw new Error('This test has no connection to the internet');
    let response;
    try { response = await fetch(url, { headers, redirect: 'manual', signal }); }
    catch (error) {
      throw new Error(`Unable to connect to ${url}. Error: ${(error.cause?.message || error.cause?.code || error.message)}`);
    }
    const next = [301, 302, 303, 307, 308].includes(response.status) && response.headers.get('location');
    if (!next || hops === 5) return response;
    await response.body?.cancel();
    url = new URL(next, url).href;
    if (!/^https?:/.test(url)) throw new Error('The server points to ' + url);
  }
}

/** `known` tells whether settings or extensions name an address. */
module.exports = function createDownloads(context, known) {
  const cache = createCache(context);
  const ready = new Map(), loading = new Map(), uses = new WeakMap(), documents = new Set();

  async function download(address) {
    // These change seldom, and are used a lot.
    if (/^https?:\/\/(json|www)\.schemastore\.org\//.test(address) && cache.recent(address, 48)) {
      const text = await cache.read(address);
      if (text) return text;
    }
    const etag = cache.etag(address);
    let response = await ask(address, etag);
    if (response.status === 304 && etag) {
      const text = await cache.read(address, true);
      if (text) return text;
      response = await ask(address);
    }
    const text = await body(response);
    if (!response.ok) {
      const status = statuses[response.status] ?? 'HTTP status code ' + response.status;
      throw new Error(text ? status + '\n' + text.slice(0, 200) : status);
    }
    const mark = response.headers.get('etag');
    if (mark) await cache.store(address, mark, text);
    return text;
  }

  async function read(name) {
    const uri = v.Uri.parse(name);
    if (!['http', 'https'].includes(uri.scheme)) {
      try {
        const doc = await v.workspace.openTextDocument(uri);
        documents.add(name);
        return doc.getText();
      } catch (error) { throw failure(codes.document, String(error?.message ?? error)); }
    }
    if (!v.workspace.getConfiguration().get(enabled)) {
      throw failure(codes.disabled, `Downloading schemas is disabled through setting '${enabled}'`);
    }
    if (!v.workspace.isTrusted) throw failure(codes.workspace, 'Downloading schemas is disabled in untrusted workspaces');
    let url;
    try { url = trusted.requestUrl(uri); } catch (error) { throw failure(codes.web, error.message); }
    const domains = v.workspace.getConfiguration().get(trusted.setting, {});
    if (!trusted.matches(url, domains) && !await known(url)) throw failure(codes.location, `Location ${url.href} is untrusted`);
    try { return await download(url.href); } catch (error) { throw failure(codes.web, error.message); }
  }

  function load(name) {
    if (ready.has(name)) return;
    let job = loading.get(name);
    if (!job) {
      job = read(name).then(text => ({ text }), ({ message, code }) => ({ message, code })).then(result => {
        // Something can change while a server answers.
        if (loading.get(name) !== job) return;
        loading.delete(name);
        ready.set(name, result);
      });
      loading.set(name, job);
    }
    return job;
  }

  return {
    async load(doc, names) {
      const own = uses.get(doc) ?? new Set();
      uses.set(doc, own);
      for (const name of names) own.add(name);
      await Promise.all([...names].map(load));
    },
    /** What this file needed before. */
    loaded: doc => new Map([...uses.get(doc) ?? []].filter(name => ready.has(name)).map(name => [name, ready.get(name)])),
    /** Whether a schema is in this document. */
    changed(uri) {
      const name = uri.toString(true);
      loading.delete(name);
      ready.delete(name);
      return documents.has(name);
    },
    reset() {
      loading.clear();
      ready.clear();
    },
    async clearCache() {
      this.reset();
      await cache.clear();
    },
  };
};
module.exports.codes = codes;
module.exports.enabled = enabled;
module.exports.reachable = reachable;
