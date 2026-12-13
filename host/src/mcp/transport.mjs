import { Transform } from 'node:stream';
import { withoutProxyAuthorization } from '../proxy-auth.mjs';
import { canChallenge } from './device.mjs';
export { discoverDevice, deviceGrant, enterpriseProviderId, enterpriseFlow } from './device.mjs';

const cap = 4 * 1024 * 1024;

// Inspection has its own consent and cancellation lifetime. A nested
// CONNECT challenge must not start a separate credential prompt.
export function fetchMcp(id, url, init) {
  return withoutProxyAuthorization(() => fetch(url, init))
    .then(response => checkedResponse(response, id, url, init));
}

// A superseded registration must never delete the replacement's definitions
// when its old disposable is subsequently released by the extension.
const active = new Map();
export function trackCollection(id, store) {
  active.get(id)?.dispose();
  active.set(id, store);
  store.add({ dispose() { if (active.get(id) === store) active.delete(id); } });
}

// Workbench disconnect has a shorter budget than graceful MCP shutdown.
// Terminate owned children synchronously, including any late spawn.
const children = new Set();
let disconnected = false;
export function shutdownMcpChildren() {
  disconnected = true;
  for (const kill of children) kill();
}

// The stock newline splitter buffers partial lines. Bound bytes before it,
// including an unterminated line. Also reap the child on workbench exit.
export function guardStreams(child, onError) {
  const kill = () => { if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL'); };
  children.add(kill);
  process.once('exit', kill);
  child.once('close', () => {
    children.delete(kill);
    process.off('exit', kill);
  });
  if (disconnected) kill();
  let bytes = 0;
  function overflow(chunk) {
    bytes += chunk.length;
    if (bytes <= cap) return false;
    if (bytes - chunk.length <= cap) {
      onError('The MCP inspection exceeded its output limit.');
      kill();
    }
    return true;
  }
  child.stderr.on('data', overflow);
  child.stderr.on('error', onError);
  return child.stdout.pipe(new Transform({
    transform(chunk, _encoding, next) { next(null, overflow(chunk) ? undefined : chunk); },
  }));
}

// Permit one reviewed device challenge, never automatic browser-based OAuth.
export function checkedResponse(response, id, url, init) {
  if (response.status === 401 && canChallenge(id, url, init)) {
    response.body?.cancel().catch(() => {});
    return response;
  }
  if (response.status === 401 || response.status === 403 || Number(response.headers.get('content-length')) > cap) {
    response.body?.cancel().catch(() => {});
    throw new Error('MCP request rejected.');
  }
  if (!response.body) return response;
  let bytes = 0;
  const body = response.body.pipeThrough(new TransformStream({
    transform(chunk, controller) {
      bytes += chunk.byteLength;
      if (bytes > cap) throw new Error('MCP response exceeds the inspection limit.');
      controller.enqueue(chunk);
    },
  }));
  return new Response(body, { status: response.status, headers: response.headers });
}
