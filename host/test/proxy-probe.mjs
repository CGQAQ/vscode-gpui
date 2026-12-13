// Some declared RPCs have no caller in the pinned extension API. Retain a
// real proxy only inside a disposable test host to exercise those methods
// through the same serialization and dispatch as extension calls.
import { registerHooks } from 'node:module';

const actor = process.env.CODE_GPUI_TEST_PROXY;
if (!/^MainThread\w+$/.test(actor)) throw new Error('Expected a main thread proxy name');
const bundle = new URL('../dist/host.mjs', import.meta.url);
registerHooks({
  load(url, context, next) {
    const loaded = next(url, context);
    if (url !== bundle.href) return loaded;
    const source = Buffer.from(loaded.source).toString();
    const marker = actor === 'MainThreadLogger'
      ? source.match(/this\._proxy = \w+\.getProxy\(MainContext\.MainThreadLogger\);/)?.[0]
      : actor === 'MainThreadDownloadService'
      ? 'extHostRpc.getProxy(MainContext.MainThreadDownloadService);'
      : actor === 'MainThreadExtensionService'
      ? 'this._mainThreadExtensionsProxy = this._extHostContext.getProxy(MainContext.MainThreadExtensionService);'
      : 'this._proxy = extHostRpc.getProxy(MainContext.' + actor + ');';
    if (!marker || source.split(marker).length !== 2) throw new Error('Review the bundled ' + actor + ' proxy');
    return { ...loaded, source: source.replace(marker, 'globalThis.testProxy = ' + marker) };
  },
});
