// Deterministic stdio-only MCP server. Never open a socket or execute tools.
const { appendFileSync } = require('node:fs');
const { createInterface } = require('node:readline');
const mode = process.argv[2];
const record = event => appendFileSync('mcp-fixture.log', event + '\n');
const reply = data => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...data }) + '\n');
const input = createInterface({ input: process.stdin });
record('started');
input.once('close', () => record('closed'));
input.on('line', text => {
  const msg = JSON.parse(text);
  record(msg.method ?? msg.error?.code);
  const send = result => reply({ id: msg.id, result });
  switch (msg.method) {
    case 'initialize':
      if (mode === 'stubborn') {
        setInterval(() => {}, 60000);
        return record('pid=' + process.pid);
      }
      if (mode === 'stall') return;
      if (mode === 'invalid') return reply({ id: 999, result: {} });
      if (process.env.GPUI_SAMPLE !== 'example-hidden' || process.env.MCP_HOST_ONLY || !msg.params.protocolVersion ||
          Object.keys(msg.params.capabilities).length || (mode === 'folder' && process.argv[3] !== process.cwd())) return process.exit(3);
      process.stderr.write('private-diagnostic\n');
      return send({ protocolVersion: msg.params.protocolVersion, serverInfo: { name: 'Local ' + mode, version: '1' },
        capabilities: { tools: {}, resources: {}, prompts: {} } });
    case 'notifications/initialized':
      return reply({ id: 'unrequested', method: 'roots/list' });
    case 'tools/list':
      return msg.params.cursor === 'page-2' ? send({ tools: [{ name: 'fixture.second' }] })
        : send({ tools: [{ name: 'fixture.first', description: 'Read-only inspection sample' }], nextCursor: 'page-2' });
    case 'resources/list': return send({ resources: [{ name: 'Sample resource', uri: 'file:///private' }] });
    case 'prompts/list': return send({ prompts: [{ name: 'Sample prompt' }] });
    default: if (msg.id !== 'unrequested' || msg.error?.code !== -32601) process.exit(4);
  }
});
