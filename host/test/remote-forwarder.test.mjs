// Ports that programs of another computer with Linux open. The test server
// can run on any system, so this gives the rules their list of programs.
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test, { mock } from 'node:test';
import { pathToFileURL } from 'node:url';
import { build } from 'esbuild';
import { source } from '../code-oss.mjs';

const dir = mkdtempSync(join(tmpdir(), 'code-gpui-test-')), bundle = join(dir, 'forwarder.mjs');
await build({ entryPoints: [resolve('src/remote/forwarder.mjs')], outfile: bundle, bundle: true, format: 'esm', platform: 'node', alias: { vs: resolve(source, 'src/vs') }, logLevel: 'error',
  tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } } });
const { createForwarder } = await import(pathToFileURL(bundle));
rmSync(dir, { recursive: true });

const settle = async () => { for (let i = 0; i < 50; i++) await null; };

function setup(values = {}) {
  const listeners = { candidates: [], forward: [], settings: [], closed: [] };
  const on = name => act => (listeners[name].push(act), { dispose() {} });
  const attributes = new Map(), forwarded = new Map(), asked = [], visited = [], saved = [], kept = new Map();
  const key = ({ host, port }) => `${host}:${port}`;
  const model = {
    candidates: [], forwarded, detected: new Map(), onCandidatesChanged: on('candidates'), onForwardPort: on('forward'),
    getAttributes: async ports => new Map(ports.filter(({ port }) => attributes.has(port)).map(({ port }) => [port, attributes.get(port)])),
  };
  const explorer = {
    async forward({ remote, source }) {
      const tunnel = { tunnelRemoteHost: remote.host, tunnelRemotePort: remote.port, localAddress: 'localhost:' + remote.port };
      if (!forwarded.has(key(remote))) forwarded.set(key(remote), { remoteHost: remote.host, remotePort: remote.port, localPort: remote.port, source });
      for (const act of listeners.forward) act({ source });
      return tunnel;
    },
    async close(remote) { forwarded.delete(key(remote)); },
  };
  const usual = { 'remote.autoForwardPorts': true, 'remote.autoForwardPortsSource': 'process', 'remote.autoForwardPortsFallback': 20 };
  const settings = { getValue: name => values[name] ?? usual[name], isSet: name => name in values, onDidChangeConfiguration: on('settings'), use(name, value) { usual[name] = value; } };
  const forwarder = createForwarder({ explorer, model, settings,
    tunnels: { onTunnelClosed: on('closed'), isPortPrivileged: port => port < 1024 }, store: { get: name => kept.get(name), store: (name, value) => kept.set(name, value) },
    commands: { link: item => 'http://' + item.remote.port }, find: remote => forwarded.has(key(remote)) ? { remote } : undefined,
    request: message => new Promise(answer => asked.push({ ...message, answer })),
    newSource() {
      const source = { token: {}, cancel() { source.cancelled = true; } };
      return source;
    },
    saveSetting: async (name, value) => { saved.push([name, value]); values[name] = value; }, showSetting() {}, log(text) { throw new Error(text); },
    visit: url => visited.push(url), preview: url => visited.push('preview ' + url) });
  /** The programs with these ports run now. */
  async function run(...ports) {
    const gone = new Map(model.candidates.filter(({ port }) => !ports.includes(port)).map(one => [key(one), one]));
    model.candidates = ports.map(port => ({ host: '127.0.0.1', port, detail: 'program ' + port, pid: port }));
    for (const act of listeners.candidates) act(gone);
    await settle();
  }
  return { attributes, forwarded, asked, visited, saved, values, kept, run, forwarder, ports: () => [...forwarded.values()].map(({ remotePort }) => remotePort) };
}

test('ports without a program can be closed together', async () => {
  const values = {}, { forwarded, forwarder, run, ports } = setup(values);
  const add = (port, hasRunningProcess) => forwarded.set('localhost:' + port, { remoteHost: 'localhost', remotePort: port, hasRunningProcess });
  forwarder.start(true);
  await run();
  add(3000, true);
  add(3001, false);
  add(3002);
  add(3003, false);
  assert.equal(await forwarder.closeUnused(), true);
  assert.deepEqual(ports(), [3000, 3002]);
  // Nobody looks for programs any more.
  values['remote.autoForwardPortsSource'] = 'output';
  add(3001, false);
  assert.equal(await forwarder.closeUnused(), false);
  delete values['remote.autoForwardPortsSource'];
  forwarder.start(false);
  assert.equal(await forwarder.closeUnused(), false);
  assert.deepEqual(ports(), [3000, 3002, 3001]);
});

test('a port is there as long as its program', async t => {
  mock.timers.enable({ apis: ['setTimeout'] });
  t.after(() => mock.timers.reset());
  const { attributes, asked, visited, run, forwarder, ports } = setup();
  forwarder.start(true);
  await run(22, 5432);
  assert.deepEqual(ports(), []);
  await run(22, 5432, 3000);
  assert.deepEqual(ports(), [3000]);
  assert.match(asked[0].title, /^Your application running on port 3000 is available\./);
  asked[0].answer({ ok: true, value: 1 });
  await settle();
  assert.deepEqual(visited, ['preview http://3000']);
  // One that was there and has a wish of the user, and one to leave alone.
  attributes.set(5432, { onAutoForward: 'silent' });
  attributes.set(6000, { onAutoForward: 'ignore' });
  await run(22, 5432, 6000);
  assert.deepEqual(ports(), [5432]);
  await run(22);
  assert.deepEqual(ports(), []);
  // Terminals only tell about ports that the list of programs doesn't have.
  await forwarder.printed({ host: 'localhost', port: 8080 });
  await forwarder.printed({ host: 'localhost', port: 80 });
  assert.deepEqual(ports(), [80]);
  // The first message is only a moment old.
  assert.equal(asked.length, 1);
});

test('a better port can come a moment later', async t => {
  mock.timers.enable({ apis: ['setTimeout'] });
  t.after(() => mock.timers.reset());
  const { asked, kept, run, forwarder } = setup();
  forwarder.start(true);
  await run();
  await run(41001);
  assert.equal(asked.length, 0);
  await run(41001, 8080);
  mock.timers.tick(3000);
  await settle();
  assert.deepEqual(asked.map(({ title }) => /port (\d+)/.exec(title)[1]), ['8080']);
  asked[0].answer({ ok: true, value: 2 });
  await settle();
  assert.deepEqual([...kept.values()], [true]);
});

test('too many ports are not forwarded for ever', async () => {
  const { asked, saved, run, forwarder, ports } = setup();
  forwarder.start(true);
  await run();
  const many = Array.from({ length: 21 }, (_, i) => 7001 + i);
  await run(...many);
  assert.deepEqual(saved, [['remote.autoForwardPortsSource', 'hybrid']]);
  const warning = asked.find(({ notice }) => notice.level === 'warn');
  assert.match(warning.title, /^Over 20 ports/);
  // What runs stays, and nothing new comes from the list of programs.
  await run(7001, 9000);
  assert.deepEqual(ports(), [7001]);
  await forwarder.printed({ host: 'localhost', port: 9000 });
  assert.deepEqual(ports(), [7001, 9000]);
  warning.answer({ ok: true, value: 0 });
  await settle();
  assert.deepEqual(saved.at(-1), ['remote.autoForwardPortsSource', 'process']);
});

test('other systems only have what terminals print', async () => {
  const { values, run, forwarder, ports } = setup();
  forwarder.start(false);
  await run();
  await run(3000);
  assert.deepEqual(ports(), []);
  await forwarder.printed({ host: 'localhost', port: 3000 });
  assert.deepEqual(ports(), [3000]);
  values['remote.autoForwardPorts'] = false;
  await forwarder.printed({ host: 'localhost', port: 4000 });
  assert.deepEqual(ports(), [3000]);
});
