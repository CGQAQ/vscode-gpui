import { raceCancellationError } from 'vs/base/common/async.js';
import { MCP } from 'vs/platform/mcp/common/modelContextProtocol.js';
import { McpConnectionState as State } from 'vs/workbench/contrib/mcp/common/mcpTypes.js';
import { check, printable } from './review.mjs';

// A read-only protocol client. No roots, sampling, elicitation, tools/call,
// prompts/get or resources/read. One in-flight call, one inspection, no cache.
const object = value => value && typeof value === 'object' && !Array.isArray(value);
const versions = new Set([MCP.LATEST_PROTOCOL_VERSION, '2025-06-18', '2025-03-26', '2024-11-05']);

export function connection(api, id, token) {
  const ready = Promise.withResolvers();
  let waiting = ready, requestId = 0, failed = false, warnings = 0, incoming = 0, closing = false;

  function fail() {
    failed = true;
    waiting?.resolve();
  }
  function state({ state }) {
    if (state === State.Kind.Stopped || state === State.Kind.Error) fail();
    if (state === State.Kind.Running) ready.resolve(true);
  }
  function send(message) {
    check(!failed && !closing && !token.isCancellationRequested);
    api.$sendMessage(id, JSON.stringify({ jsonrpc: MCP.JSONRPC_VERSION, ...message })).catch(fail);
  }
  function message(text) {
    if (closing || failed || token.isCancellationRequested) return;
    try {
      check(++incoming <= 256 && typeof text === 'string' && text.length <= 2 * 1024 * 1024);
      const msg = JSON.parse(text);
      check(msg.jsonrpc === MCP.JSONRPC_VERSION);
      if (typeof msg.method === 'string') {
        if (msg.id === undefined) return;
        check(Number.isSafeInteger(msg.id) || printable(msg.id, 128));
        send(msg.method === 'ping' ? { id: msg.id, result: {} }
          : { id: msg.id, error: { code: -32601, message: 'Method not supported' } });
        return;
      }
      check(requestId > 0 && msg.id === requestId && waiting && !msg.error && object(msg.result));
      waiting.resolve(msg.result);
      waiting = undefined;
    } catch { fail(); }
  }
  async function call(method, params) {
    const reply = waiting = Promise.withResolvers();
    send({ id: ++requestId, method, params });
    const value = await raceCancellationError(reply.promise, token);
    check(!failed && value);
    return value;
  }
  async function inspect(options) {
    await api.$startMcp(id, options);
    check(await raceCancellationError(ready.promise, token));
    const init = await call('initialize', {
      protocolVersion: MCP.LATEST_PROTOCOL_VERSION,
      clientInfo: { name: 'Code GPUI', version: CODE_OSS_VERSION }, capabilities: {},
    });
    check(versions.has(init.protocolVersion) && object(init.capabilities) &&
      printable(init.serverInfo?.name) && printable(init.serverInfo.version));
    send({ method: 'notifications/initialized' });
    const items = [{ label: init.serverInfo.name, description: 'Server · ' + init.serverInfo.version,
      detail: 'Protocol ' + init.protocolVersion }];
    for (const [key, label] of [['tools', 'Tool'], ['resources', 'Resource'], ['prompts', 'Prompt']]) {
      if (!object(init.capabilities[key])) continue;
      let cursor, page = 0;
      const seen = new Set();
      do {
        const result = await call(key + '/list', cursor ? { cursor } : {});
        check(Array.isArray(result[key]));
        for (const value of result[key]) {
          if (!printable(value?.name, 160) || !value.name.trim()) continue;
          const detail = typeof value.description === 'string' ? value.description.replace(/\s+/g, ' ').slice(0, 320) : '';
          items.push({ label: value.name, description: label, detail: printable(detail, 320) ? detail : '' });
          if (items.length > 100) break;
        }
        cursor = result.nextCursor;
        if (!cursor) break;
        check(printable(cursor, 2048) && !seen.has(cursor));
        seen.add(cursor);
      } while (++page < 4 && items.length <= 100);
      if (cursor || items.length > 100) {
        items.push({ label: 'Additional results omitted', description: 'Inspection limit' });
        break;
      }
    }
    if (warnings) items[0].detail += ' · ' + warnings + ' server diagnostics';
    return items;
  }

  return { state, message, inspect, finish() { closing = true; }, log(level) { if (level >= 4) warnings++; } };
}
