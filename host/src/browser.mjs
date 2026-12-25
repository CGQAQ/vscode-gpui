// Browser extensions run in an extension host of their own, with the real API
// objects. The vm supplies worker-like globals, never an isolation boundary.
import { ExtHostExtensionService as NodeService } from 'vs/workbench/api/node/extHostExtensionService.js';
import { FileAccess } from 'vs/base/common/network.js';
import { URI } from 'vs/base/common/uri.js';
import { ExtensionRuntime } from 'vs/workbench/api/common/extHostTypes.js';
import { createRequire } from 'node:module';
import { realpath } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { isWithin } from './workspace.mjs';
import { registerResolver, resolveManaged } from './managed-resolvers.mjs';
import { isOwn } from './remote/authorities.mjs';
import { nodeNavigator } from './navigator.mjs';
import { role } from './apart/role.mjs';

// This function also runs in each dedicated worker thread. Keep it self-contained
// so the packaged app can ship a single host bundle and no worker script files.
async function browserRuntime(load, { root, href, name, module, entryBlob }, api, navigator = globalThis.navigator) {
  const { parentPort, Worker, MessagePort } = load('node:worker_threads');
  const { readFileSync, realpathSync } = load('node:fs');
  const { readFile, realpath } = load('node:fs/promises');
  const { fileURLToPath } = load('node:url');
  const { relative, isAbsolute, sep } = load('node:path');
  const vm = load('node:vm');
  const events = new EventTarget();
  const workers = new Set();
  let closed = false;

  // Node's object URL store is shared by all VMs on a thread. Only accept
  // registrations from this extension (or this dedicated worker) and drop
  // outstanding registrations along with the rest of the runtime.
  const objects = new Map();
  const objectKey = url => String(url).split('#', 1)[0];
  class RuntimeURL extends URL {
    static createObjectURL(blob) {
      if (closed) throw new DOMException('Worker scope is closed', 'InvalidStateError');
      const id = super.createObjectURL(blob);
      objects.set(id, blob);
      return id;
    }
    static revokeObjectURL(url) {
      const id = objectKey(url);
      if (objects.delete(id)) super.revokeObjectURL(id);
    }
  }
  const location = new RuntimeURL(href);
  function object(url) {
    const blob = objects.get(objectKey(url));
    if (!blob) throw new DOMException('Unknown or revoked object URL', 'SecurityError');
    return blob;
  }

  function within(path) {
    const rel = relative(root, path);
    if (rel === '..' || rel.startsWith('..' + sep) || isAbsolute(rel)) throw new Error('Resource outside extension');
    return path;
  }
  function local(url) {
    if (url.protocol !== 'file:') throw new Error('Expected a local extension resource');
    return within(fileURLToPath(url));
  }
  async function resource(url) {
    return readFile(within(await realpath(local(url))));
  }
  function dispose() {
    closed = true;
    for (const worker of workers) worker.terminate();
    for (const id of objects.keys()) URL.revokeObjectURL(id);
    objects.clear();
  }

  // Preserve ports passed only in the transfer list, not in the message body.
  function post(port, data, options) {
    const transfer = Array.isArray(options) ? options : options?.transfer ?? [];
    port.postMessage({ data, ports: transfer.filter(item => item instanceof MessagePort) }, transfer);
  }
  function receive(port, target, handlers) {
    function emit(event) {
      if (closed || (target !== events && !workers.has(target))) return;
      target.dispatchEvent(event);
      handlers['on' + event.type]?.call(handlers, event);
    }
    port.on('message', packet => emit(new MessageEvent('message', packet)));
    port.on('messageerror', data => emit(new MessageEvent('messageerror', { data })));
    port.on('error', error => emit(Object.assign(new Event('error'), { error, message: error.message })));
  }

  class BrowserWorker extends EventTarget {
    #thread;
    constructor(path, options = {}) {
      super();
      if (closed) throw new DOMException('Worker scope is closed', 'InvalidStateError');
      const url = new URL(path, location);
      // Object URLs are thread-local. Capture the immutable Blob during the
      // constructor so revoking the URL immediately cannot race worker startup.
      const blob = url.protocol === 'blob:' ? object(url) : undefined;
      if (!blob) local(url);
      const bootstrap = '(' + browserRuntime.toString() + ')(require, require("node:worker_threads").workerData)';
      const thread = this.#thread = new Worker(bootstrap, {
        eval: true, stdout: true, stderr: true,
        workerData: { root, href: url.href, name: options.name || '', module: options.type === 'module', entryBlob: blob },
      });
      workers.add(this);
      thread.once('exit', () => workers.delete(this));
      // Worker output must never be written directly to the JSON bridge.
      for (const stream of [thread.stdout, thread.stderr]) {
        stream.on('data', data => console.log(data.toString()));
      }
      receive(thread, this, this);
    }
    postMessage(data, transfer) { post(this.#thread, data, transfer); }
    terminate() {
      workers.delete(this);
      this.#thread.terminate();
    }
  }

  // As in VS Code, the global scope of an extension has no messages.
  const blocked = key => () => console.warn("'" + key + "' has been blocked");
  const globals = {
    location, name, Worker: BrowserWorker, URL: RuntimeURL,
    addEventListener: api ? blocked('addEventListener') : events.addEventListener.bind(events),
    removeEventListener: events.removeEventListener.bind(events),
    dispatchEvent: events.dispatchEvent.bind(events),
    async fetch(resourceOrRequest, init) {
      const url = new URL(resourceOrRequest?.url ?? resourceOrRequest, location);
      if (url.protocol === 'blob:') object(url);
      if (url.protocol !== 'file:') return fetch(resourceOrRequest, init);
      const bytes = await resource(url);
      const headers = url.pathname.endsWith('.wasm') ? { 'Content-Type': 'application/wasm' } : {};
      return new Response(bytes, { headers });
    },
    importScripts(...urls) {
      if (api) throw new Error("'importScripts' has been blocked");
      if (module) throw new TypeError('importScripts is unavailable in module workers');
      for (const path of urls) {
        const url = new URL(path, location);
        const code = readFileSync(within(realpathSync(local(url))), 'utf8');
        runScript(code, url.href);
      }
    },
  };
  for (const key of [
    'console', 'crypto', 'performance', 'structuredClone', 'atob', 'btoa',
    'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'queueMicrotask',
    'AbortController', 'AbortSignal', 'Blob', 'File', 'FormData', 'Headers', 'Request', 'Response',
    'ReadableStream', 'WritableStream', 'TransformStream', 'TextEncoder', 'TextDecoder',
    'TextEncoderStream', 'TextDecoderStream', 'CompressionStream', 'DecompressionStream',
    'URLSearchParams', 'WebSocket', 'MessageChannel', 'MessagePort', 'MessageEvent',
    'Event', 'EventTarget', 'CustomEvent', 'DOMException', 'BroadcastChannel',
    'ArrayBuffer', 'SharedArrayBuffer', 'Uint8Array', 'DataView',
  ]) globals[key] = globalThis[key];
  globals.navigator = navigator;
  globals.self = globals;
  if (api) {
    globals.postMessage = blocked('postMessage');
    globals.close = blocked('close');
  } else {
    // Worker scopes declare these. Strict code, including every module, cannot
    // assign a handler that the global object does not already have.
    globals.onmessage = globals.onmessageerror = globals.onerror = null;
    globals.postMessage = (data, transfer) => post(parentPort, data, transfer);
    globals.close = () => {
      dispose();
      parentPort.close();
      setImmediate(() => process.exit(0));
    };
  }
  const context = vm.createContext(globals, { name: href });

  function runScript(code, identifier) {
    vm.runInContext(code, context, {
      filename: identifier,
      importModuleDynamically: id => importModuleDynamically(id, { identifier }),
    });
  }

  // Each extension or worker owns one module graph. Cache before linking for
  // cycles, share concurrent imports and never delegate to Node's resolver.
  const modules = new Map();
  function resolveModule(specifier, referrer) {
    if (specifier === 'vscode' && api) return specifier;
    if (!/^(?:\.\.?\/|\/|file:|blob:)/.test(specifier)) throw new Error('Unsupported browser module: ' + specifier);
    return new URL(specifier, referrer).href;
  }
  async function createModule(identifier) {
    if (!vm.SourceTextModule) throw new Error('Browser ES modules require Node --experimental-vm-modules');
    if (identifier === 'vscode') {
      const keys = Object.keys(api).filter(key => key !== 'default');
      return new vm.SyntheticModule(['default', ...keys], function () {
        this.setExport('default', api);
        for (const key of keys) this.setExport(key, api[key]);
      }, { context, identifier });
    }
    const url = new URL(identifier);
    const source = url.protocol === 'blob:'
      ? await (identifier === href && entryBlob ? entryBlob : object(url)).text()
      : (await resource(url)).toString('utf8');
    return new vm.SourceTextModule(source, {
      context, identifier, importModuleDynamically,
      initializeImportMeta(meta) {
        meta.url = identifier;
        meta.resolve = specifier => resolveModule(specifier, identifier);
      },
    });
  }
  function link(specifier, referrer) {
    const id = resolveModule(specifier, referrer.identifier || href);
    if (!modules.has(id)) modules.set(id, createModule(id));
    return modules.get(id);
  }
  let linking = Promise.resolve();
  async function importModuleDynamically(specifier, referrer) {
    const entry = await link(specifier, referrer);
    // Serialize linking only. Evaluation may await another import.
    const linked = linking.then(() => entry.status === 'unlinked' ? entry.link(link) : undefined);
    linking = linked.catch(() => {});
    await linked;
    await entry.evaluate();
    return entry;
  }

  try {
    let exports;
    if (module) {
      exports = (await importModuleDynamically(href, { identifier: href })).namespace;
    } else if (api) {
      const bundle = { exports: {} };
      const run = vm.compileFunction((await resource(location)).toString('utf8'), ['module', 'exports', 'require'], {
        filename: fileURLToPath(location), parsingContext: context, importModuleDynamically,
      });
      run(bundle, bundle.exports, specifier => {
        if (specifier === 'vscode') return api;
        throw new Error('Browser extensions must bundle dependencies: ' + specifier);
      });
      exports = bundle.exports;
    } else if (entryBlob) {
      runScript(await entryBlob.text(), href);
    } else {
      globals.importScripts(href);
    }
    if (!api) {
      // Messages stay queued on the port until top-level await has completed.
      if (!closed) receive(parentPort, events, globals);
      return;
    }
    return {
      async activate(extensionContext) {
        try {
          const result = typeof exports?.activate === 'function'
            ? await exports.activate.call(globals, extensionContext) : exports;
          extensionContext.subscriptions.push({ dispose });
          return result;
        } catch (error) {
          dispose();
          throw error;
        }
      },
      deactivate: () => exports?.deactivate?.call(globals),
    };
  } catch (error) {
    dispose();
    throw error;
  }
}

// The build registers this subclass only at the upstream service injection
// point. Normal desktop entry points keep their original loader and hooks.
export class ExtHostExtensionService extends NodeService {
  registerRemoteAuthorityResolver(prefix, resolver, owner) {
    return registerResolver(prefix, resolver, owner, () => super.registerRemoteAuthorityResolver(prefix, resolver));
  }

  $resolveAuthority(authority, attempt) {
    if (!isOwn(authority)) return resolveManaged(this, authority, attempt);
    // The window asks again after a loss, but others may still use the way they know.
    this._extHostManagedSockets.keepsSockets = true;
    return super.$resolveAuthority(authority, attempt);
  }

  constructor(...services) {
    super(...services);
    if (role.web) this.extensionRuntime = ExtensionRuntime.Webworker;
  }

  _getEntryPoint(extension) {
    return role.web ? extension.browser : super._getEntryPoint(extension);
  }

  _loadCommonJSModule(extension, uri, times) {
    if (!role.web) return super._loadCommonJSModule(extension, uri, times);
    return this._loadBrowser(extension, uri, times, false);
  }

  _loadESMModule(extension, uri, times) {
    if (!role.web) return super._loadESMModule(extension, uri, times);
    return this._loadBrowser(extension, uri, times, true);
  }

  async _loadBrowser(extension, uri, times, module) {
    const entry = URI.revive(await this._mainThreadExtensionsProxy.$asBrowserUri(uri));
    // The worker VM loads from disk. Validate the translated location against
    // the original package root, including after resolving symlinks.
    const local = FileAccess.uriToFileUri(entry);
    if (local.scheme !== 'file') throw new Error('Expected a local browser extension');
    const root = await realpath(extension.extensionLocation.fsPath);
    const file = await realpath(/\.[cm]?js$/i.test(local.fsPath) ? local.fsPath : local.fsPath + '.js');
    if (!isWithin(root, file)) throw new Error('Resource outside extension');
    const load = createRequire(file);
    await this._extHostLocalizationService.initializeLocalizedMessages(extension);
    times.codeLoadingStart();
    try {
      return await browserRuntime(load, { root, href: pathToFileURL(file).href, name: '', module }, load('vscode'), nodeNavigator);
    } finally {
      times.codeLoadingStop();
    }
  }
}
