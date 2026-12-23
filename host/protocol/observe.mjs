// Preloaded only in a disposable test host. Observe the actual receivers,
// including classes, object spreads and services installed after startup.
// Do not log any arguments, results, document text or user identifiers.
import { randomUUID } from 'node:crypto';
import { registerHooks } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const bundle = new URL('../dist/host.mjs', import.meta.url);
const trace = process.env.CODE_GPUI_PROTOCOL_TRACE;
// Mark the entire dedicated client process, including startup, to avoid
// attributing any of its calls to the ordinary integration suite.
const prefix = process.env.CODE_GPUI_CONTRACT_TEST === '1' ? 'contract-' : '';
const inventory = process.env.CODE_GPUI_PROTOCOL_INVENTORY;
const calls = new Set();
const registered = new Map();

function methods(service) {
  const result = Object.create(null);
  for (let obj = service; obj && obj !== Object.prototype; obj = Object.getPrototypeOf(obj)) {
    for (const [key, descriptor] of Object.entries(Object.getOwnPropertyDescriptors(obj))) {
      if (key.startsWith('$') && typeof descriptor.value === 'function') {
        result[key] ??= Function.prototype.toString.call(descriptor.value);
      }
    }
  }
  return result;
}

globalThis.observeProtocol = (prototype, contexts) => {
  const names = new Map(Object.entries(contexts).map(([name, id]) => [id.nid, name]));
  const { set, _doInvokeHandler } = prototype;
  if (typeof set !== 'function' || typeof _doInvokeHandler !== 'function') throw Error('Review RPC observation hooks');
  if (inventory) {
    prototype.set = function (identifier, service) {
      const result = set.call(this, identifier, service);
      registered.set(names.get(identifier.nid), service);
      return result;
    };
    process.once('exit', () => writeFileSync(inventory, JSON.stringify(Object.fromEntries(
      Object.keys(contexts).map(name => [name, registered.has(name) ? methods(registered.get(name)) : null]),
    ))));
  }
  if (trace) {
    prototype._doInvokeHandler = function (id, method, args) {
      if (typeof this._locals[id]?.[method] === 'function') calls.add(names.get(id) + '.' + method);
      return _doInvokeHandler.call(this, id, method, args);
    };
    // Windows reuses process IDs within one test run.
    process.once('exit', () => writeFileSync(join(trace, prefix + randomUUID() + '.json'), JSON.stringify([...calls])));
  }
};

// Keep the test hooks out of the production artifact. Fail loudly if the
// pinned bundler stops exposing the expected registration point.
registerHooks({
  load(url, context, next) {
    if (url !== bundle.href) return next(url, context);
    const source = readFileSync(bundle, 'utf8');
    const marker = /^var \w+ = new RPCProtocol\(/gm;
    if (source.split(marker).length !== 2) throw Error('Review RPC bootstrap in dist/host.mjs');
    const hook = 'globalThis.observeProtocol(RPCProtocol.prototype, { ...MainContext, ...ExtHostContext });\n';
    return { source: source.replace(marker, match => hook + match), format: 'module', shortCircuit: true };
  },
});
