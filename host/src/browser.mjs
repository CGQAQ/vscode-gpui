// Trusted, single-file browser entry points can share desktop extensions'
// real API objects and extension registry. A vm context supplies worker-like
// globals. It is a compatibility layer, never an isolation boundary.
import { ExtHostExtensionService as NodeService } from 'vs/workbench/api/node/extHostExtensionService.js';
import { createRequire } from 'node:module';
import { readFile, realpath } from 'node:fs/promises';
import { resolve, relative, isAbsolute } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createContext, compileFunction } from 'node:vm';
import { Worker as NodeWorker } from 'node:worker_threads';

function local(root, url) {
  const path = fileURLToPath(url);
  const rel = relative(root, path);
  if (isAbsolute(rel) || rel === '..' || rel.startsWith('../')) throw new Error('Resource outside extension');
  return path;
}

// Use a separate thread for extension-owned classic workers. Keep their
// stdout off the JSON bridge, including output from third-party bundles.
function classicWorker(load) {
  const { parentPort, workerData } = load('node:worker_threads');
  const { readFileSync } = load('node:fs');
  const { runInThisContext } = load('node:vm');
  const events = new EventTarget();
  globalThis.self = globalThis;
  globalThis.name = workerData.name;
  globalThis.location = new URL(workerData.url);
  globalThis.addEventListener = events.addEventListener.bind(events);
  globalThis.removeEventListener = events.removeEventListener.bind(events);
  globalThis.dispatchEvent = events.dispatchEvent.bind(events);
  globalThis.postMessage = (data, transfer) => parentPort.postMessage(data, transfer);
  globalThis.close = () => parentPort.close();
  globalThis.importScripts = (...urls) => {
    for (const path of urls) {
      const url = new URL(path, location);
      runInThisContext(readFileSync(url, 'utf8'), { filename: url.href });
    }
  };
  parentPort.on('message', data => {
    const event = new MessageEvent('message', { data });
    events.dispatchEvent(event);
    globalThis.onmessage?.(event);
  });
  importScripts(location);
}

function workerClass(root, location) {
  return class Worker extends EventTarget {
    constructor(path, options = {}) {
      super();
      const url = new URL(path, location);
      local(root, url);
      if (options.type === 'module') throw new Error('Module workers are unsupported');
      this.worker = new NodeWorker('(' + classicWorker.toString() + ')(require)', {
        eval: true, stdout: true, stderr: true, workerData: { name: options.name || '', url: url.href },
      });
      for (const stream of [this.worker.stdout, this.worker.stderr]) {
        stream.on('data', data => console.log(data.toString()));
      }
      this.worker.on('message', data => this.emit(new MessageEvent('message', { data })));
      this.worker.on('error', error => this.emit(Object.assign(new Event('error'), { error, message: error.message })));
    }
    emit(event) {
      this.dispatchEvent(event);
      this['on' + event.type]?.(event);
    }
    postMessage(data, transfer) { this.worker.postMessage(data, transfer?.transfer ?? transfer); }
    terminate() { this.worker.terminate(); }
  };
}

function globals(root, file) {
  const location = pathToFileURL(file);
  const events = new EventTarget();
  const context = {
    location, Worker: workerClass(root, location),
    addEventListener: events.addEventListener.bind(events),
    removeEventListener: events.removeEventListener.bind(events),
    dispatchEvent: events.dispatchEvent.bind(events),
    async fetch(resource, init) {
      const url = new URL(resource?.url ?? resource, location);
      if (url.protocol !== 'file:') return fetch(resource, init);
      const path = await realpath(local(root, url));
      local(root, pathToFileURL(path));
      return new Response(await readFile(path));
    },
  };
  for (const key of [
    'console', 'crypto', 'navigator', 'performance', 'structuredClone', 'atob', 'btoa',
    'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'queueMicrotask',
    'AbortController', 'AbortSignal', 'Blob', 'File', 'FormData', 'Headers', 'Request', 'Response',
    'ReadableStream', 'WritableStream', 'TransformStream', 'TextEncoder', 'TextDecoder',
    'URL', 'URLSearchParams', 'WebSocket', 'MessageChannel', 'MessagePort', 'MessageEvent',
    'Event', 'EventTarget', 'CustomEvent', 'DOMException', 'BroadcastChannel',
    'ArrayBuffer', 'SharedArrayBuffer', 'Uint8Array', 'DataView',
  ]) context[key] = globalThis[key];
  context.self = context;
  return createContext(context, { name: location.href });
}

// The build registers this subclass only at the upstream service injection
// point. Normal desktop entry points keep their original loader and hooks.
export class ExtHostExtensionService extends NodeService {
  _getEntryPoint(extension) {
    return super._getEntryPoint(extension) || extension.browser;
  }

  async _loadCommonJSModule(extension, uri, times) {
    if (extension?.main || !extension?.browser) return super._loadCommonJSModule(extension, uri, times);
    const root = resolve(extension.extensionLocation.fsPath);
    const file = await realpath(/\.[cm]?js$/i.test(uri.fsPath) ? uri.fsPath : uri.fsPath + '.js');
    local(root, pathToFileURL(file));
    const api = createRequire(file)('vscode');
    const requireApi = name => {
      if (name === 'vscode') return api;
      throw new Error('Browser extensions must bundle dependencies: ' + name);
    };
    await this._extHostLocalizationService.initializeLocalizedMessages(extension);
    const code = await readFile(file, 'utf8');
    const module = { exports: {} };
    times.codeLoadingStart();
    try {
      const run = compileFunction(code, ['module', 'exports', 'require'], {
        filename: file, parsingContext: globals(root, file),
      });
      run(module, module.exports, requireApi);
      return module.exports;
    } finally {
      times.codeLoadingStop();
    }
  }

  _loadESMModule(extension, uri, times) {
    if (extension?.main || !extension?.browser) return super._loadESMModule(extension, uri, times);
    throw new Error('Browser entry points must be bundled as CommonJS');
  }
}
