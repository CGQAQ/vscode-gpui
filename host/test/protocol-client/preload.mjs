// Direct protocol tests use a disposable host. Connect the fixture to the
// real extension-side RPC endpoint without exporting it from the shipped API.
// Chain the usual observation hook. Never call a receiver directly.
import { registerHooks } from 'node:module';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const bundle = pathToFileURL(resolve('dist/host.mjs')).href;
registerHooks({
  load(url, context, next) {
    const loaded = next(url, context);
    if (url !== bundle) return loaded;
    const source = loaded.source.toString();
    const marker = 'this._rpcProtocol = new RPCProtocol(protocol, null, uriTransformer);';
    if (source.split(marker).length !== 2) throw Error('Review the Code OSS extension-side RPC bootstrap');
    const attach = [
      'globalThis.protocolFixture = {',
      '  power: this._rpcProtocol.getProxy(MainContext.MainThreadPower),',
      '  testing: this._rpcProtocol.getProxy(MainContext.MainThreadTesting),',
      '  auth: this._rpcProtocol.getProxy(MainContext.MainThreadAuthentication),',
      '  tunnels: this._rpcProtocol.getProxy(MainContext.MainThreadTunnelService),',
      '  bytes: text => VSBuffer.fromString(text),',
      '};',
    ].join('\n');
    return { ...loaded, source: source.replace(marker, () => marker + '\n' + attach) };
  },
});
