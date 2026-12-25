// Ports of another computer that a window with a folder there forwards. Both
// computers are this one, so a port gets another number here.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, get } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const fixture = join(import.meta.dirname, 'remote-fixture');
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/i, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;

const code = `const { workspace, window, commands, env, Uri } = require('vscode');
exports.activate = context => {
  const name = context.extension.id.slice(5), say = value => window.showInformationMessage(JSON.stringify(value));
  let tunnel;
  context.subscriptions.push(commands.registerCommand(name + '.run', async (what, port) => {
    if (what === 'open') {
      tunnel = await workspace.openTunnel({ remoteAddress: { host: 'localhost', port }, label: 'of ' + name });
      tunnel.onDidDispose(() => say('gone'));
      return say([tunnel.remoteAddress.port, tunnel.localAddress]);
    }
    if (what === 'close') return void tunnel.dispose();
    if (what === 'list') return say((await workspace.tunnels).map(({ remoteAddress }) => remoteAddress.port));
    if (what === 'link') return say((await env.asExternalUri(Uri.parse('http://localhost:' + port + '/a?b=c'))).toString(true));
    if (what === 'attributes') context.subscriptions.push(workspace.registerPortAttributesProvider({ portRange: port },
      { providePortAttributes: () => ({ port, autoForwardAction: 5 }) }));
    say('done');
  }));
};`;

const read = url => new Promise((resolve, reject) => get(url, response => {
  let text = '';
  response.setEncoding('utf8').on('data', part => { text += part; }).on('end', () => resolve(text));
}).on('error', reject));

test('ports of another computer are forwarded over its connection', async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files'), sites = [];
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    for (const site of sites) site.close();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  async function site(name) {
    const one = createServer((request, response) => response.end(name + ' ' + request.url));
    one.listen(0, '127.0.0.1');
    await once(one, 'listening');
    sites.push(one);
    return one.address().port;
  }
  const install = (dir, name, more) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'package.json'), JSON.stringify({ publisher: 'test', name, displayName: 'The ' + name, version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './main.js',
      enabledApiProposals: ['tunnels', 'portsAttributes'], contributes: { commands: [{ command: name + '.run', title: 'Run' }] }, ...more }));
    writeFileSync(join(dir, 'main.js'), code);
  };
  const far = join(there, 'far'), copy = join(p.dir, 'copy'), near = join(p.dir, 'near');
  install(far, 'far');
  install(copy, 'far');
  install(near, 'near', { extensionKind: ['ui'] });
  mkdirSync(files, { recursive: true });
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' },
      far: { first: 2, extensions: [{ location: address(far), builtin: false }] } }) };
  const h = await launch(t, p, fixture, near, copy);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const run = (side, ...args) => {
    h.send({ type: 'command', id: side + '.run', args });
    return h.message();
  };
  /** The rows of the view, once there are so many. */
  async function ports(count) {
    let rows;
    do ({ ports: rows } = await h.next('ports')); while (rows.length !== count);
    return rows.map(({ key, address, label, origin }) => ({ key, address, label, origin }));
  }

  // The user forwards one. Its number is taken here.
  const first = await site('first');
  h.send({ type: 'command', id: 'remote.tunnel.forwardInline' });
  const input = await h.next('portInput');
  assert.equal(input.kind, 'new');
  h.result(input, String(first));
  const [row] = await ports(1);
  assert.deepEqual([row.key, row.label, row.origin], ['localhost:' + first, '', 'User Forwarded']);
  h.send({ type: 'command', id: 'remote.tunnel.label' });
  h.result(await h.next('portInput'), row.key);
  const label = await h.next('portInput');
  assert.deepEqual([label.kind, label.key, label.value], ['label', row.key, String(first)]);
  h.result(label, 'Site');
  assert.equal((await ports(1))[0].label, 'Site');
  assert.notEqual(row.address, row.key);
  assert.equal(await read(`http://${row.address}/x`), 'first /x');

  // Extensions of both sides open and close them.
  for (const side of ['near', 'far']) {
    const port = await site(side), [remote, local] = await run(side, 'open', port);
    assert.equal(remote, port);
    assert.equal(await read(`http://${local}/`), side + ' /');
    const rows = await ports(2);
    assert.deepEqual(rows.find(({ key }) => key === 'localhost:' + port), { key: 'localhost:' + port, address: local, label: 'of ' + side, origin: 'The ' + side });
    assert.deepEqual((await run('far', 'list')).sort(), [first, port].sort());
    assert.equal(await run(side, 'close'), 'gone');
    await ports(1);
    await assert.rejects(read(`http://${local}/`));
  }

  // A link to a port leads to the address here.
  const linked = await site('linked');
  const link = await run('far', 'link', linked);
  assert.match(link, /^http:\/\/localhost:\d+\/a\?b=c$/);
  assert.equal(await read(link), 'linked /a?b=c');
  await ports(2);
  // It is the same for one that the user opens in a terminal.
  h.send({ type: 'openForwarded', url: `http://127.0.0.1:${linked}/c` });
  const page = await h.next('openExternal');
  assert.equal(await read(page.url), 'linked /c');
  h.result(page, true);

  // A program prints its address. Of several ports only the best one counts.
  const printed = await site('printed');
  h.send({ type: 'portPrinted', host: '127.0.0.1', port: printed });
  const rows = await ports(3);
  assert.equal(rows.find(({ key }) => key.endsWith(':' + printed)).origin, 'Auto Forwarded');
  const told = await h.next('pick');
  assert.equal(told.title, `Your application running on port ${printed} is available.  [See all forwarded ports](command:~remote.forwardedPorts.focus)`);
  assert.deepEqual(told.items.map(({ label }) => label), ['Open in Browser', 'Preview in Editor', "Don't Show Again"]);
  h.result(told, 0);
  const visit = await h.next('openExternal');
  assert.equal(await read(visit.url), 'printed /');
  h.result(visit, true);

  // An extension wants to have one ignored.
  const ignored = await site('ignored');
  await run('far', 'attributes', ignored);
  h.send({ type: 'portPrinted', host: 'localhost', port: ignored });
  h.send({ type: 'command', id: 'remote.tunnel.copyAddressCommandPalette' });
  const all = await h.next('pick');
  assert.equal(all.items.length, 3);
  assert(!all.items.some(({ label }) => label.includes(String(ignored))));
  h.result(all, undefined, false);
  await h.stop();

  // The next window has the port of the user again.
  const next = await launch(t, p, fixture, near, copy);
  next.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  let back;
  do ({ ports: back } = await next.next('ports')); while (!back.length);
  assert.deepEqual(back.map(({ key, label, origin }) => [key, label, origin]), [['localhost:' + first, 'Site', 'User Forwarded']]);
  assert.equal(await read(`http://${back[0].address}/`), 'first /');
  await next.stop();
});
