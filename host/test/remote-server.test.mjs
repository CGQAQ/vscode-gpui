import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createConnection, createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';
import fixture from './remote-fixture/server.cjs';

const server = await buildServer();
const module = pathToFileURL(join(server, 'out/client.js')).href;

const endings = new WeakMap();
/** What was opened last ends first. */
function after(t, end) {
  if (!endings.has(t)) {
    endings.set(t, []);
    t.after(async () => { for (const end of endings.get(t).reverse()) await end(); });
  }
  endings.get(t).push(end);
}

let copies = 0;
/** What the client remembers about its connections belongs to one test. */
async function client(t) {
  const { connect, startHost, ...rest } = await import(module + '?' + ++copies);
  const ending = open => async (...args) => {
    const connection = await open(...args);
    after(t, connection.end);
    return connection;
  };
  return { ...rest, connect: ending(connect), startHost: ending(startHost) };
}

function folder(t) {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  after(t, () => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 }));
  return dir;
}

async function start(t, args) {
  const running = await fixture.startServer({ server, dir: folder(t), args });
  after(t, running.stop);
  return running;
}

/** Why a connection fails. The client never cleans up after that, so its process ends. */
async function refusal(address, options) {
  const code = `const { connect } = await import(${JSON.stringify(module)});
    try { await connect(() => (${JSON.stringify(address)}), ${JSON.stringify(options)}); console.log('connected'); }
    catch (error) { console.log(error.message); }
    process.exit();`;
  const { stdout } = await promisify(execFile)(process.execPath, ['--input-type=module', '-e', code]);
  return stdout.trim();
}

async function until(done, what) {
  for (let i = 0; i < 400; i++) {
    if (await done()) return;
    await new Promise(resolve => setTimeout(resolve, 25));
  }
  assert.fail('Waited in vain for ' + what());
}

test('the server tells about its computer and serves its files', async t => {
  const there = await start(t);
  const { connect, OperatingSystem, VSBuffer } = await client(t);
  const c = await connect(() => there);
  const { environment, files, uri } = c;
  const system = { win32: OperatingSystem.Windows, darwin: OperatingSystem.Macintosh }[process.platform] ?? OperatingSystem.Linux;
  assert.equal(environment.os, system);
  assert.equal(environment.userHome.toString(), uri(there.home).toString());
  assert.equal(environment.connectionToken, there.token);

  const at = (...names) => uri(join(there.files, ...names));
  const read = async (...names) => Buffer.from(await files.readFile(at(...names), {})).toString();
  assert.deepEqual(await files.readdir(at()), [['side.txt', 1]]);
  assert.equal(await read('side.txt'), 'there\n');

  await files.mkdir(at('new'));
  await files.writeFile(at('new', 'a.txt'), VSBuffer.fromString('ä\n').buffer, { create: true, overwrite: false });
  assert.equal(readFileSync(join(there.files, 'new/a.txt'), 'utf8'), 'ä\n');
  assert.equal((await files.stat(at('new', 'a.txt'))).size, 3);
  await files.rename(at('new', 'a.txt'), at('new', 'b.txt'), { overwrite: false });
  assert.deepEqual((await files.readdir(at('new'))).map(([name]) => name), ['b.txt']);
  await files.delete(at('new'), { recursive: true, useTrash: false, atomic: false });
  assert.ok(!existsSync(join(there.files, 'new')));
  await assert.rejects(files.stat(at('new')), { name: /^EntryNotFound/ });
});

test('the server tells what other programs change', async t => {
  const there = await start(t);
  const { connect } = await client(t);
  const c = await connect(() => there);
  const seen = new Set();
  c.files.onDidChangeFile(changes => {
    for (const { type, resource } of changes) seen.add(type + ' ' + resource.path.split('/files/')[1]);
  });
  const errors = [];
  c.files.onDidWatchError(text => errors.push(text));
  c.files.watch(c.uri(there.files), { recursive: true, excludes: ['**/cache/**'] });
  mkdirSync(join(there.files, 'cache'));
  mkdirSync(join(there.files, 'src'));
  // The watcher needs a moment to start, and nothing says when it has.
  let count = 0;
  await until(() => {
    writeFileSync(join(there.files, 'side.txt'), 'there ' + ++count);
    writeFileSync(join(there.files, 'cache/a.txt'), String(count));
    // Right after a file was created, macOS tells about that again.
    return seen.has('0 side.txt') || seen.has('1 side.txt');
  }, () => 'a change, but got ' + JSON.stringify([...seen, ...errors]));
  writeFileSync(join(there.files, 'src/new.txt'), '');
  await until(() => seen.has('1 src/new.txt'), () => 'a new file, but got ' + JSON.stringify([...seen]));
  rmSync(join(there.files, 'src/new.txt'));
  await until(() => seen.has('2 src/new.txt'), () => 'a deleted file, but got ' + JSON.stringify([...seen]));
  assert.ok(![...seen].some(change => change.includes('cache/a.txt')), JSON.stringify([...seen]));
});

test('a wrong token or another version is refused', async t => {
  const { stop, log, ...there } = await start(t);
  assert.match(await refusal({ ...there, token: 'wrong' }), /Unauthorized client refused/);
  assert.match(await refusal(there, { commit: 'other' }), /version mismatch/);
  const { commit } = JSON.parse(readFileSync(join(server, 'product.json')));
  assert.equal(await refusal(there, { commit }), 'connected');
  const { host, port } = there;
  const answer = await fetch(`http://${host}:${port}/version`);
  assert.equal(await answer.text(), commit);
  const file = `http://${host}:${port}/vscode-remote-resource?path=${encodeURIComponent(join(there.files, 'side.txt'))}`;
  assert.equal((await fetch(file)).status, 403);
  assert.equal(await (await fetch(`${file}&tkn=${there.token}`)).text(), 'there\n');
});

test('a lost connection comes back, and nothing is lost', async t => {
  const there = await start(t);
  // The network between both computers.
  const wires = new Set();
  const network = createServer(near => {
    const far = createConnection(there.port, there.host), wire = [near, far];
    wires.add(wire);
    near.pipe(far).pipe(near);
    for (const end of wire) end.on('error', () => {}).on('close', () => { wires.delete(wire); near.destroy(); far.destroy(); });
  });
  await new Promise(resolve => network.listen(0, '127.0.0.1', resolve));
  after(t, () => { network.close(); for (const wire of wires) wire[0].destroy(); });
  let asked = 0;
  const { connect } = await client(t);
  const c = await connect(() => { asked++; return { ...there, port: network.address().port }; });
  for (const wire of wires) wire[0].destroy();
  await until(() => c.states.includes('lost'), () => 'the loss, but got ' + c.states);
  // This waits for the new connection.
  const bytes = await c.files.readFile(c.uri(join(there.files, 'side.txt')), {});
  assert.equal(Buffer.from(bytes).toString(), 'there\n');
  await until(() => c.states.includes('connected'), () => 'the connection, but got ' + c.states);
  assert.deepEqual(c.states, ['lost', 'running', 'connected'], c.log.lines.join('\n'));
  assert.equal(asked, 2);
});

test('the server starts an extension host', async t => {
  const there = await start(t);
  const { startHost } = await client(t);
  await startHost(() => there);
});

test('the resolver of an extension starts the server and reaches it', async t => {
  const p = project(t), dir = folder(t);
  const h = await launch(t, { ...p, env: { CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: dir } }, 'test/remote-fixture');
  h.command('workbench.action.remote.checkManagedConnection');
  h.result(await h.next('pick'), 'managed');
  h.result(await h.next('modalMessage'), 1);
  assert.match((await h.next('message')).text, /^Managed connection verified by local\.remote/);
  assert.equal(readFileSync(join(dir, 'files/side.txt'), 'utf8'), 'there\n');
  await h.stop();
});
