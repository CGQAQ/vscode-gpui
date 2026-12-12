// Trusted browser extensions share desktop extensions' real API objects and
// registry. The vm supplies worker-like globals, never an isolation boundary.
import { ExtHostExtensionService as NodeService } from 'vs/workbench/api/node/extHostExtensionService.js';
import { createRequire } from 'node:module';
import { realpath } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { isWithin } from './workspace.mjs';

// This function also runs in each dedicated worker thread. Keep it self-contained
// so the packaged app can ship a single host bundle and no worker script files.
async function browserRuntime(load, { root, href, name, module }, api) {
  const { parentPort, Worker, MessagePort } = load('node:worker_threads');
  const { readFileSync, realpathSync } = load('node:fs');
  const { readFile, realpath } = load('node:fs/promises');
  const { fileURLToPath } = load('node:url');
  const { relative, isAbsolute, sep } = load('node:path');
  const vm = load('node:vm');
  const location = new URL(href);
  const events = new EventTarget();
  const workers = new Set();
  let closed = false;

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
  }

  // Preserve ports passed only in the transfer list, not in the message body.
  function post(port, data, options) {
    const transfer = Array.isArray(options) ? options : options?.transfer ?? [];
    port.postMessage({ data, ports: transfer.filter(item => item instanceof MessagePort) }, transfer);
  }
  function receive(port, target, handlers) {
    function emit(event) {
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
      local(url);
      const bootstrap = '(' + browserRuntime.toString() + ')(require, require("node:worker_threads").workerData)';
      const thread = this.#thread = new Worker(bootstrap, {
        eval: true, stdout: true, stderr: true,
        workerData: { root, href: url.href, name: options.name || '', module: options.type === 'module' },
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

  const globals = {
    location, name, Worker: BrowserWorker,
    addEventListener: events.addEventListener.bind(events),
    removeEventListener: events.removeEventListener.bind(events),
    dispatchEvent: events.dispatchEvent.bind(events),
    async fetch(resourceOrRequest, init) {
      const url = new URL(resourceOrRequest?.url ?? resourceOrRequest, location);
      if (url.protocol !== 'file:') return fetch(resourceOrRequest, init);
      const bytes = await resource(url);
      const headers = url.pathname.endsWith('.wasm') ? { 'Content-Type': 'application/wasm' } : {};
      return new Response(bytes, { headers });
    },
    importScripts(...urls) {
      if (module) throw new TypeError('importScripts is unavailable in module workers');
      for (const path of urls) {
        const url = new URL(path, location);
        const code = readFileSync(within(realpathSync(local(url))), 'utf8');
        vm.runInContext(code, context, {
          filename: url.href,
          importModuleDynamically: id => importModuleDynamically(id, { identifier: url.href }),
        });
      }
    },
  };
  for (const key of [
    'console', 'crypto', 'navigator', 'performance', 'structuredClone', 'atob', 'btoa',
    'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'queueMicrotask',
    'AbortController', 'AbortSignal', 'Blob', 'File', 'FormData', 'Headers', 'Request', 'Response',
    'ReadableStream', 'WritableStream', 'TransformStream', 'TextEncoder', 'TextDecoder',
    'TextEncoderStream', 'TextDecoderStream', 'CompressionStream', 'DecompressionStream',
    'URL', 'URLSearchParams', 'WebSocket', 'MessageChannel', 'MessagePort', 'MessageEvent',
    'Event', 'EventTarget', 'CustomEvent', 'DOMException', 'BroadcastChannel',
    'ArrayBuffer', 'SharedArrayBuffer', 'Uint8Array', 'DataView',
  ]) globals[key] = globalThis[key];
  globals.self = globals;
  if (!api) {
    globals.postMessage = (data, transfer) => post(parentPort, data, transfer);
    globals.close = () => {
      dispose();
      parentPort.close();
      setImmediate(() => process.exit(0));
    };
  }
  const context = vm.createContext(globals, { name: href });

  // Each extension or worker owns one module graph. Cache before linking for
  // cycles, share concurrent imports and never delegate to Node's resolver.
  const modules = new Map();
  function resolveModule(specifier, referrer) {
    if (specifier === 'vscode' && api) return specifier;
    if (!/^(?:\.\.?\/|\/|file:)/.test(specifier)) throw new Error('Unsupported browser module: ' + specifier);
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
    const source = await resource(new URL(identifier));
    return new vm.SourceTextModule(source.toString('utf8'), {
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
  _getEntryPoint(extension) {
    return super._getEntryPoint(extension) || extension.browser;
  }

  _loadCommonJSModule(extension, uri, times) {
    if (extension?.main || !extension?.browser) return super._loadCommonJSModule(extension, uri, times);
    return this._loadBrowser(extension, uri, times, false);
  }

  _loadESMModule(extension, uri, times) {
    if (extension?.main || !extension?.browser) return super._loadESMModule(extension, uri, times);
    return this._loadBrowser(extension, uri, times, true);
  }

  async _loadBrowser(extension, uri, times, module) {
    const root = await realpath(extension.extensionLocation.fsPath);
    const file = await realpath(/\.[cm]?js$/i.test(uri.fsPath) ? uri.fsPath : uri.fsPath + '.js');
    if (!isWithin(root, file)) throw new Error('Resource outside extension');
    const load = createRequire(file);
    await this._extHostLocalizationService.initializeLocalizedMessages(extension);
    times.codeLoadingStart();
    try {
      return await browserRuntime(load, { root, href: pathToFileURL(file).href, name: '', module }, load('vscode'));
    } finally {
      times.codeLoadingStop();
    }
  }
}
