import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileName } from '../extensions/javascript-debug/profile.mjs';
import { Client, files } from './js-debug-client.mjs';

const same = path => process.platform === 'win32' ? path.toLowerCase() : path;
const json = path => JSON.parse(readFileSync(path, 'utf8'));

const BUSY = `function slow(end) {
  let sum = 0;
  while (Date.now() < end) sum += Math.sqrt(sum + 1);
  return sum;
}
function quick() { return 1; }
let rounds = 0;
const timer = setInterval(() => {
  slow(Date.now() + 5);
  quick();
  if (++rounds === globalThis.last) clearInterval(timer);
}, 6);
console.log('ready');
`;

/** Where a function of a profile is in the files. */
function placesOf(profile, name) {
  const { locations } = profile.$vscode;
  return locations.filter(({ callFrame }) => callFrame.functionName === name).map(({ locations: [at] }) => at && [same(at.source.path), at.lineNumber + 1]);
}

test('files of profiles are named after the time', () => {
  assert.equal(fileName('cpu', new Date(2026, 0, 2, 3, 4, 5)), 'profile-2026-01-02-03-04-05.cpuprofile');
  assert.equal(fileName('snapshot', new Date(2026, 10, 12, 13, 14, 15)), 'profile-2026-11-12-13-14-15.heapsnapshot');
});

test('a profile of a program that runs, without its breakpoints', async t => {
  const { dir, at } = files(t, { 'a.js': BUSY });
  const client = new Client(t);
  await client.start({ request: 'launch', program: at('a.js'), cwd: dir, __workspace: dir });
  await client.says('ready');
  const { file } = await client.send('startProfile', { kind: 'cpu', file: at('one.cpuprofile') });
  assert.equal(file, at('one.cpuprofile'));
  const begun = await client.next('profileStarted');
  assert.deepEqual([begun.kind, begun.file], ['cpu', file]);
  await assert.rejects(client.send('startProfile', { kind: 'cpu' }), /running already/);
  // Nothing stops here while the profile runs, also not what is new.
  await client.breakpoints(at('a.js'), [10]);
  await new Promise(done => setTimeout(done, 300));
  assert.ok(!client.events.some(({ event }) => event === 'stopped'));
  assert.deepEqual((await client.send('stopProfile', {})).files, [file]);
  assert.equal((await client.next('profileEnded')).error, undefined);
  const profile = json(file);
  assert.deepEqual(placesOf(profile, 'slow'), [[same(at('a.js')), 1]]);
  assert.equal(profile.$vscode.rootPath, dir);
  assert.ok(profile.samples.length > 20);
  // Now the breakpoint counts.
  assert.equal((await client.stop()).place, '<anonymous> a.js:10');
  await assert.rejects(client.send('stopProfile', {}), /No profile is running/);
});

test('a profile that ends at a breakpoint, and one with a duration', async t => {
  const { dir, at } = files(t, { 'a.js': BUSY });
  const client = new Client(t);
  await client.start({ request: 'launch', program: at('a.js'), cwd: dir }, { breakpoints: { [at('a.js')]: [9] } });
  const stop = await client.stop();
  const [other, last] = await client.breakpoints(at('a.js'), [9, { line: 11, condition: 'rounds > 20' }]);
  assert.ok(other.verified && last.verified);
  // It goes on by itself, and passes the first breakpoint many times.
  await client.send('startProfile', { threadId: stop.threadId, kind: 'cpu', file: at('two.cpuprofile'), points: [last.id] });
  const end = await client.stop();
  assert.equal(end.place, '<anonymous> a.js:11');
  assert.deepEqual(end.hitBreakpointIds, [last.id]);
  assert.equal(await client.value('rounds', end.frameId), '21');
  assert.equal((await client.next('profileEnded')).file, at('two.cpuprofile'));
  assert.ok(json(at('two.cpuprofile')).nodes.length > 3);
  assert.equal((await client.go('continue', end)).place, '<anonymous> a.js:9');
  await client.send('startProfile', { threadId: stop.threadId, kind: 'cpu', file: at('three.cpuprofile'), duration: 0.2 });
  assert.equal((await client.next('profileEnded')).file, at('three.cpuprofile'));
  const { startTime, endTime } = json(at('three.cpuprofile'));
  assert.ok(endTime - startTime > 150_000 && endTime - startTime < 2_000_000, String(endTime - startTime));
});

test('a profile from the start to the end of a program', async t => {
  const { dir, at } = files(t, { 'a.js': 'globalThis.last = 5;\n' + BUSY, 'b.js': 'globalThis.last = 5;\n' + BUSY + 'setTimeout(() => process.exit(3), 60);\n' });
  for (const name of ['a.js', 'b.js']) {
    const client = new Client(t);
    await client.start({ request: 'launch', program: at(name), cwd: dir, __workspace: dir, profileStartup: true });
    const { file, error } = await client.next('profileEnded');
    assert.equal(error, undefined, name);
    assert.deepEqual(placesOf(json(file), 'slow'), [[same(at(name)), 2]]);
    await client.next('terminated');
  }
});

test('stopping a program keeps its profile', async t => {
  const { dir, at } = files(t, { 'a.js': BUSY });
  const client = new Client(t);
  await client.start({ request: 'launch', program: at('a.js'), cwd: dir });
  await client.says('ready');
  await client.send('startProfile', { kind: 'cpu', file: at('one.cpuprofile') });
  await client.send('terminate', {});
  await client.next('terminated');
  assert.ok(json(at('one.cpuprofile')).nodes.length);
});

test('profiles and a picture of the memory', async t => {
  const { dir, at } = files(t, { 'a.js': `class Kept { constructor(i) { this.text = 'kept ' + i; } }
const all = [];
setInterval(function grow() { for (let i = 0; i < 2000; i++) all.push(new Kept(i)); if (all.length > 100000) all.length = 0; }, 2);
console.log('ready');
` });
  const client = new Client(t);
  await client.start({ request: 'launch', program: at('a.js'), cwd: dir });
  await client.says('ready');
  await client.send('startProfile', { kind: 'heap', file: at('one.heapprofile') });
  await new Promise(done => setTimeout(done, 400));
  await client.send('stopProfile', {});
  const profile = json(at('one.heapprofile'));
  assert.ok(placesOf(profile, 'grow').some(([path, line]) => path === same(at('a.js')) && line === 3));
  assert.ok(profile.head.children.length && !profile.nodes);
  await client.send('startProfile', { kind: 'snapshot', file: at('one.heapsnapshot') });
  const { snapshot, strings } = json(at('one.heapsnapshot'));
  assert.ok(snapshot.node_count > 1000 && strings.includes('Kept'));
  await assert.rejects(client.send('startProfile', { kind: 'other' }), /no profiles of the kind/);
});

test('a profile names the sources of compiled files', async t => {
  const map = { version: 3, sources: ['a.ts'], names: [], sourcesContent: [null], mappings: 'AAAA;AACA;AACA;AACA;AACA;AACA;AACA;AACA;AACA;AACA;AACA;AACA;AACA' };
  const { dir, at } = files(t, { 'a.ts': '// The source.\n', 'a.js': BUSY + '//# sourceMappingURL=a.js.map\n', 'a.js.map': JSON.stringify(map) });
  const client = new Client(t);
  await client.start({ request: 'launch', program: at('a.js'), cwd: dir });
  await client.says('ready');
  await client.send('startProfile', { kind: 'cpu', file: at('one.cpuprofile'), duration: 0.2 });
  await client.next('profileEnded');
  assert.deepEqual(placesOf(json(at('one.cpuprofile')), 'slow'), [[same(at('a.ts')), 1]]);
  assert.ok(existsSync(at('one.cpuprofile')));
});
