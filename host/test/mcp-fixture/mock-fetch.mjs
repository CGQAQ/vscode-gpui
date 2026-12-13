// Process-local, fail-closed transport for tests. Never delegate to the network.
import { appendFileSync } from 'node:fs';
globalThis.fetch = async (url, init) => {
  const target = new URL(url);
  const headers = new Headers(init.headers);
  const auth = headers.get('Authorization') === 'Bearer local-example-only';
  const input = init.method === 'POST' ? JSON.parse(new TextDecoder().decode(init.body)) : {};
  appendFileSync(process.env.MCP_MOCK_LOG, [target.hostname, target.pathname, input.method ?? init.method, auth].join(' ') + '\n');
  if (target.hostname !== 'fixture.invalid' || headers.get('X-Sample') !== 'example-hidden') throw new Error('Unexpected fetch');
  if (target.pathname === '/https-redirect') return new Response(null, { status: 307, headers: { Location: 'https://unapproved.invalid/other' } });
  if (target.pathname === '/https-challenge') return new Response(null, { status: 401,
    headers: { 'WWW-Authenticate': 'Bearer resource_metadata="https://unapproved.invalid/auth"' } });
  if (init.method === 'GET') return new Response(null, { status: 405 });
  if (init.method === 'DELETE' || input.method === 'notifications/initialized') return new Response(null, { status: 202 });
  const result = input.method === 'initialize' ? {
    protocolVersion: input.params.protocolVersion, serverInfo: { name: 'Mock HTTP', version: '1' }, capabilities: { tools: {} },
  } : { tools: [{ name: auth ? 'authenticated.sample' : 'anonymous.sample' }] };
  return Response.json({ jsonrpc: '2.0', id: input.id, result }, { headers: { 'Mcp-Session-Id': 'synthetic' } });
};
