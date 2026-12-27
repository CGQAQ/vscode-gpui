// What the pages of profiles show, and the editor that they are in.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { writeHeapSnapshot } from 'node:v8';
import { barsOf, readProfile } from '../extensions/javascript-profiles/model.mjs';
import { bottomUp, bytes, chosen, ownerOf, shortPlace, time, topDown } from '../extensions/javascript-profiles/rows.mjs';
import { marks } from '../extensions/javascript-profiles/chart.mjs';
import { Snapshot } from '../extensions/javascript-profiles/snapshot.mjs';
import { uselessDebuggers } from '../src/script-debugger.mjs';
import { displayPath, launch, project, tabless } from './helpers.mjs';

const frame = (functionName, url = '', lineNumber = -1, columnNumber = -1) => ({ functionName, scriptId: '1', url, lineNumber, columnNumber });
const app = 'file:///home/src/app.js';

/** main calls work twice, and work calls itself once. The collector comes in between. */
const small = {
  nodes: [
    { id: 1, callFrame: frame('(root)'), children: [2, 6, 7] },
    { id: 2, callFrame: frame('main', app, 0, 0), children: [3, 5] },
    { id: 3, callFrame: frame('work', app, 9, 4), children: [4] },
    { id: 4, callFrame: frame('work', app, 9, 4) },
    { id: 5, callFrame: frame('read', 'node:fs', 100, 2) },
    { id: 6, callFrame: frame('(idle)') },
    { id: 7, callFrame: frame('(garbage collector)') },
  ],
  startTime: 1000, endTime: 1100, samples: [2, 3, 4, 7, 4, 5, 6, 3], timeDeltas: [0, 10, 10, 10, 5, 15, 20, 10],
};
const read = profile => readProfile(JSON.stringify(profile));
const plain = rows => rows.map(({ name, self, total }) => [name, self, total]);

test('a profile says what each function took', () => {
  const model = read(small);
  assert.equal(model.all, 100);
  const by = Object.fromEntries(model.functions.map(({ name, self, total }) => [name, [self, total]]));
  // The last sample lasts to the end, and what calls itself counts once.
  assert.deepEqual(by, { '(root)': [0, 100], main: [10, 85], work: [55, 55], read: [20, 20], '(idle)': [10, 10], '(garbage collector)': [5, 5] });
  const [work] = bottomUp(model, 'WORK');
  assert.deepEqual(plain(work.children()), [['main', 30, 55], ['work', 25, 0]]);
  assert.deepEqual(plain(work.children()[1].children()), [['main', 25, 0]]);
  assert.equal(work.children()[0].more, false);
  const [main, ...rest] = topDown(model);
  assert.deepEqual(plain([main, ...rest]), [['main', 10, 85], ['(idle)', 10, 10], ['(garbage collector)', 5, 5]]);
  assert.deepEqual(plain(main.children()), [['work', 30, 55], ['read', 20, 20]]);
  // A filter finds names and files, and keeps the way to them.
  assert.deepEqual(plain(topDown(model, 'node:fs')), [['main', 10, 85]]);
  assert.deepEqual(plain(topDown(model, 'node:fs')[0].children()), [['read', 20, 20]]);
  assert.deepEqual(bottomUp(model, 'app.js:10').map(({ name }) => name), ['work']);
  assert.deepEqual([chosen(model, ' '), bottomUp(model, 'nothing')], [undefined, []]);
});

test('the chart has a bar for each call', () => {
  const model = read(small), named = barsOf(model).map(row => row.map(([from, to, node]) => [from, to, model.functions[model.fn[node]].name]));
  assert.deepEqual(named, [
    [[0, 70, 'main'], [80, 100, 'main']],
    [[10, 50, 'work'], [50, 70, 'read'], [80, 100, 'work']],
    [[20, 50, 'work']],
    [[30, 35, '(garbage collector)']],
  ]);
  assert.deepEqual(marks(0, 95, 5), [0, 20, 40, 60, 80]);
  assert.deepEqual(marks(12, 13, 3), [12, 12.5, 13]);
});

test('old files, samples out of order, and files without samples', () => {
  const { samples, timeDeltas, ...rest } = small;
  const model = read({ ...rest, nodes: rest.nodes.map(({ children, ...node }) => ({ ...node, parent: rest.nodes.find(({ children }) => children?.includes(node.id))?.id, hitCount: node.id === 4 ? 3 : node.id === 2 ? 1 : 0 })) });
  assert.deepEqual(bottomUp(model).map(({ name, self }) => [name, self]), [['main', 25], ['work', 75]]);
  // Without times the bars are as wide as what they took.
  assert.deepEqual(barsOf(model).map(row => row.map(([from, to]) => [from, to])), [[[0, 100]], [[0, 75]], [[0, 75]]]);
  const mixed = read({ ...small, samples: [2, 5, 3], timeDeltas: [0, 50, -20], endTime: 1060 });
  assert.deepEqual(mixed.functions.filter(({ self }) => self).map(({ name, self }) => [name, self]), [['main', 30], ['work', 20], ['read', 10]]);
  assert.throws(() => readProfile('{"nodes":['), /not a whole profile/);
  assert.throws(() => readProfile('{"a":1}'), /not a profile/);
});

test('a heap profile, places and units', () => {
  const model = read({ head: { callFrame: frame('(root)'), selfSize: 0, id: 1, children: [
    { callFrame: frame('', app, 4, 0), selfSize: 100, id: 2, children: [{ callFrame: frame('grow', 'file:///home/node_modules/kit/index.js', 1, 0), selfSize: 2900, id: 3, children: [] }] }] }, samples: [] });
  assert.deepEqual([model.unit, model.all, model.samples], ['bytes', 3000, undefined]);
  assert.deepEqual(plain(bottomUp(model)), [['(anonymous)', 100, 3000], ['grow', 2900, 2900]]);
  assert.deepEqual(model.functions.map(ownerOf), ['native', 'own', 'package']);
  assert.equal(ownerOf({ place: { url: 'node:fs', line: 1 } }), 'runtime');
  assert.equal(shortPlace({ url: app, line: 4 }, '/home'), 'src/app.js:5');
  assert.equal(shortPlace({ path: 'C:\\work\\a b.js', line: 0 }, 'c:\\Work'), 'a b.js:1');
  assert.equal(shortPlace({ url: 'file:///c:/work/a%20b.js', line: 0 }, 'c:\\Work'), 'a b.js:1');
  assert.deepEqual([999, 1000, 12_345_678].map(bytes), ['999 B', '1.00 kB', '12.3 MB']);
  assert.deepEqual([5, 1500, 12_000_000].map(time), ['0.01 ms', '1.50 ms', '12.00 s']);
});

/** A snapshot with these objects: `[type, name, size, [[way, label, to]…]]`. */
function snapshotOf(objects) {
  const strings = [], types = ['hidden', 'array', 'string', 'object', 'code', 'closure', 'synthetic'], ways = ['context', 'element', 'property', 'internal', 'hidden', 'shortcut', 'weak'];
  const word = text => strings.includes(text) ? strings.indexOf(text) : strings.push(text) - 1;
  const nodes = objects.flatMap(([type, name, size, links = []], i) => [types.indexOf(type), word(name), i * 2 + 1, size, links.length]);
  const edges = objects.flatMap(([,,, links = []]) => links.flatMap(([way, label, to]) => [ways.indexOf(way), typeof label === 'number' ? label : word(label), to * 5]));
  const meta = { node_fields: ['type', 'name', 'id', 'self_size', 'edge_count'], node_types: [types, 'string', 'number', 'number', 'number'],
    edge_fields: ['type', 'name_or_index', 'to_node'], edge_types: [ways, 'string_or_number', 'node'] };
  return new Snapshot(JSON.stringify({ snapshot: { meta, node_count: objects.length }, nodes, edges, strings }));
}

test('a heap snapshot says what would be free without an object', () => {
  const s = snapshotOf([
    ['synthetic', '', 0, [['shortcut', 'global', 1]]],
    ['object', 'Shelf', 10, [['property', 'a', 2], ['property', 'b', 3], ['weak', 'c', 6], ['internal', '1 / part of key (Box @7) -> value (run @13) pair in WeakMap (table @3)', 6]]],
    ['object', 'Box', 20, [['property', 'inner', 4], ['property', 'both', 5]]],
    ['object', 'Box', 30, [['property', 'both', 5], ['internal', '2 / part of key (Box @7) -> value (run @13) pair in WeakMap (table @3)', 6]]],
    ['object', 'Box', 40, [['property', 'up', 2]]],
    ['string', 'a text', 50],
    ['closure', 'run', 60],
  ]);
  const by = Object.fromEntries(s.overview().classes.map(({ name, ...row }) => [name, [row.count, row.size, row.kept]]));
  // Two boxes have the text, so it belongs to the shelf. A box in a box counts once.
  // What a WeakMap has for a key belongs to the key.
  assert.deepEqual(by, { Shelf: [1, 10, 210], Box: [3, 90, 150], '(string)': [1, 50, 50], Function: [1, 60, 60] });
  assert.equal(s.overview().all, 210);
  const boxes = s.objects(1).rows;
  assert.deepEqual(boxes.map(({ node, kept }) => [node, kept]), [[3, 90], [2, 60], [4, 40]]);
  assert.deepEqual(s.content(1).rows.map(({ label, name }) => [label, name]), [['b', 'Box'], ['a', 'Box'], ['1 / part of key (Box @7) -> value (run @13) pair in WeakMap (table @3)', 'run()']]);
  assert.deepEqual(s.holders(5).rows.map(({ node, label, size }) => [node, label, size]), [[2, 'both', 20], [3, 'both', 30]]);
  assert.equal(s.content(2).rows.find(({ label }) => label === 'both').name, '"a text"');
  assert.deepEqual([s.objects(1, 0, 2).rest, s.objects(1, 2, 2).rows.length], [1, 1]);
  assert.throws(() => new Snapshot('{}'), /not a heap snapshot/);
});

test('a heap snapshot of a real program', t => {
  const { dir } = project(t);
  class Shelved { constructor(i) { this.list = new Uint8Array(1000 + i); } }
  const all = Array.from({ length: 50 }, (_, i) => new Shelved(i));
  const s = new Snapshot(readFileSync(writeHeapSnapshot(join(dir, 'one.heapsnapshot')), 'utf8'));
  assert.equal(all.length, 50);
  const { classes, all: size } = s.overview(), row = classes.find(({ name }) => name === 'Shelved');
  assert.equal(row.count, 50);
  assert.ok(row.kept > 50_000 && row.kept < size, String(row.kept));
  const [first] = s.objects(row.id, 0, 1).rows;
  assert.ok(s.content(first.node).rows.some(({ label, name }) => label === 'list' && name === 'Uint8Array'));
  assert.ok(s.holders(first.node).rows.some(({ name }) => name === 'Array'));
});

test('another extension for profiles takes over', () => {
  assert.deepEqual(uselessDebuggers(['gpui.javascript-debug', 'gpui.javascript-profiles']), []);
  assert.deepEqual(uselessDebuggers(['gpui.javascript-debug', 'gpui.javascript-profiles', 'ms-vscode.vscode-js-profile-table']), ['gpui.javascript-profiles']);
  assert.deepEqual(uselessDebuggers(['ms-vscode.js-debug', 'gpui.javascript-profiles']), ['gpui.javascript-debug']);
});

test('the editor for profiles reads a file, opens sources and leaves lenses', { skip: tabless }, async t => {
  const p = project(t), source = join(p.root, 'app.js'), path = join(p.root, 'one.cpuprofile');
  const text = 'function main() {}\n\n\n\n\n\n\n\n\n    function work() {}\n';
  writeFileSync(source, text);
  writeFileSync(path, JSON.stringify(small).replaceAll(app, pathToFileURL(source).href));
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'javascript-profiles' };
  const h = await launch(t, p);
  h.send({ type: 'document', path: source, version: 1, languageId: 'javascript', text, active: true, dirty: false });
  h.send({ type: 'openEditor', path });
  const panel = await h.next('panel'), post = message => h.send({ type: 'webviewMessage', id: panel.id, message });
  assert.match(panel.html, /view\.js/);
  post({ type: 'ready' });
  const { message: { type, model } } = await h.next('postMessage');
  assert.equal(type, 'profile');
  const work = model.functions.findIndex(({ name }) => name === 'work');
  assert.deepEqual([model.functions[work].self, model.functions[work].place.line], [55, 9]);
  post({ type: 'open', fn: work });
  const place = await h.next('selection');
  assert.deepEqual([displayPath(place.path), place.anchor], [displayPath(source), { line: 9, character: 4 }]);
  h.send({ type: 'codeLenses', session: 1, path: source, version: 1 });
  assert.deepEqual((await h.next('codeLenses')).items.map(({ line, title }) => [line, title]), [[0, '0.01 ms Self Time, 0.09 ms Total Time (85.0%)'], [9, '0.06 ms Self Time, 0.06 ms Total Time (55.0%)']]);
  h.send({ type: 'close', path });
  await h.stop();
});

test('the editor for snapshots answers for its objects', { skip: tabless }, async t => {
  const p = project(t), path = join(p.root, 'one.heapsnapshot'), wrong = join(p.root, 'two.heapsnapshot');
  writeHeapSnapshot(path);
  writeFileSync(wrong, 'nothing');
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'javascript-profiles' };
  const h = await launch(t, p);
  async function open(path) {
    h.send({ type: 'openEditor', path });
    const { id } = await h.next('panel'), post = message => h.send({ type: 'webviewMessage', id, message });
    post({ type: 'ready' });
    return { post, ...(await h.next('postMessage')).message };
  }
  const { post, type, model } = await open(path);
  assert.equal(type, 'snapshot');
  const { id } = model.classes.find(({ name }) => name === 'Map');
  post({ type: 'rows', request: 7, what: 'objects', of: id, from: 0 });
  const { message } = await h.next('postMessage');
  assert.deepEqual([message.request, message.rows[0].name], [7, 'Map']);
  assert.deepEqual([(await open(wrong)).message], ['This file is not a whole heap snapshot.']);
  await h.stop();
});
