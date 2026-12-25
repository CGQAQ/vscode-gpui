import { createHash } from 'node:crypto';

/** The start of a connection never needs more bytes than this. */
export const maxHeader = 16 * 1024;

// A provider returning arbitrary bytes, a login page or a cached upgrade does
// not establish that a live transport to a compatible server is available.
export function checkResponse(header, key) {
  const [status, ...lines] = header.split('\r\n');
  if (!/^HTTP\/1\.1 101(?: |$)/.test(status)) return false;
  const fields = new Map();
  for (const line of lines) {
    const colon = line.indexOf(':');
    const name = line.slice(0, colon).toLowerCase();
    if (colon < 1 || fields.has(name)) return false;
    fields.set(name, line.slice(colon + 1).trim());
  }
  const expected = createHash('sha1').update(key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
  return fields.get('upgrade')?.toLowerCase() === 'websocket' &&
    fields.get('connection')?.toLowerCase().split(/\s*,\s*/).includes('upgrade') &&
    fields.get('sec-websocket-accept') === expected;
}

/** The key in the request that VS Code writes. */
export const keyOf = request => request.match(/Sec-WebSocket-Key: (.+)\r\n/)[1];
