import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const ranges = (...spans) => spans.map(([line, character, last, column]) => ({
  start: { line, character }, end: { line: last, character: column },
}));

async function setup(t, ...extra) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/visible-ranges-fixture'), ...extra);
  const inspect = async (views, events = []) => {
    h.command('test.visibleRanges');
    assert.deepEqual(await h.message(), { views, events });
  };
  await inspect([]);
  const { path } = p;
  const file = id => ({ kind: 'text', title: 'test.js', id, path });
  const tabs = (...tabs) => h.send({
    type: 'tabs', tabs, active: tabs.length ? 0 : -1,
    groups: tabs.length ? tabs.map((_, i) => ({ id: i + 1, indices: [i], active: i }))
      : [{ id: 1, indices: [], active: -1 }],
  });
  const doc = {
    type: 'document', path, version: 1, languageId: 'javascript', text: 'alpha 😀\r\nbeta\r\n\r\ndelta', active: true, dirty: false,
  };
  const viewport = { type: 'visibleRanges', path, version: 1 };
  return { h, inspect, tabs, doc, file, viewport };
}

test('split visible ranges follow tab identity, report folded gaps and stay quiet across identical updates', async t => {
  const { h, inspect, tabs, doc, file, viewport } = await setup(t);
  const a = file('left');
  const b = file('right');
  const first = [[0, 0, 0, 8], [2, 0, 3, 5]];
  const last = [[3, 1, 3, 5]];
  const left = { ...viewport, tabId: a.id, ranges: ranges(...first) };
  const right = { ...viewport, tabId: b.id, ranges: ranges(...last) };
  h.send({ ...doc, tabId: a.id });
  tabs(a, b);
  await inspect([[1, []], [2, []]]);
  h.send(left);
  h.send(right);
  const views = [[1, first], [2, last]];
  await inspect(views, views);
  h.send(right);
  h.send(left);
  tabs(a, b);
  h.send({ ...doc, tabId: a.id, version: 2, text: doc.text.replace('beta', 'next') });
  h.send({ ...left, version: 2 });
  h.send({ ...right, version: 2 });
  await inspect(views);
  tabs(b, a);
  h.send({ ...right, ranges: [] }); // old version
  await inspect([[1, last], [2, first]]);
  h.send({ ...left, version: 2, ranges: [] });
  await inspect([[1, last], [2, []]], [[2, []]]);
  h.send({ type: 'tabs', active: 0, tabs: [a, b], groups: [{ id: 1, indices: [0, 1], active: 0 }] });
  h.send({ ...right, version: 2, ranges: ranges(...first) }); // hidden
  tabs(a, b);
  await inspect([[1, []], [2, []]]);
  tabs(a);
  h.send({ ...right, version: 2 });
  tabs(a, file('replacement'));
  h.send({ ...right, version: 2 });
  await inspect([[1, []], [2, []]]);
  await h.stop();
});

test('initial measurements can arrive between a tab and its model in either order', async t => {
  const { h, inspect, tabs, doc, file, viewport } = await setup(t);
  const first = [[0, 6, 0, 8]];
  const last = [[2, 0, 2, 0]];
  tabs(file('a'));
  h.send({ ...viewport, tabId: 'a', ranges: ranges(...first) });
  h.send({ ...doc, tabId: 'a' });
  await inspect([[1, first]]);
  h.send({ ...doc, tabId: 'b', active: false });
  h.send({ ...viewport, tabId: 'b', ranges: ranges(...last) });
  tabs(file('a'), file('b'));
  await inspect([[1, first], [2, last]]);
  tabs();
  h.send({ type: 'close', path: doc.path });
  tabs(file('c'));
  h.send({ ...viewport, tabId: 'c', ranges: ranges(...first) });
  h.send({ ...doc, tabId: 'c', version: 2 });
  await inspect([[1, []]]);
  h.send({ type: 'close', path: doc.path });
  tabs(file('d'));
  h.send({ ...viewport, tabId: 'd', ranges: ranges(...first) });
  h.send({ type: 'tabs', active: 0, tabs: [file('a'), file('d')], groups: [{ id: 1, indices: [0, 1], active: 0 }] });
  h.send({ ...doc, tabId: 'a' });
  tabs(file('a'), file('d'));
  await inspect([[1, []], [2, []]]);
  await h.stop();
});

test('invalid, partial, stale or ambiguous measurements never publish a viewport', async t => {
  const { h, inspect, tabs, doc, file, viewport } = await setup(t);
  tabs(file('current'));
  h.send({ ...doc, tabId: 'current' });
  const actual = [[1, 0, 1, 4]];
  const update = { ...viewport, tabId: 'current', ranges: ranges(...actual) };
  for (const bad of [
    { tabId: undefined }, { tabId: 'other' }, { version: 0 }, { version: 2 },
    { path: doc.path + '2' }, { uri: 'file:///other' }, { model: 1 },
    { ranges: null }, { ranges: [null] }, { ranges: [{ start: {} }] },
    { ranges: ranges([null, 0, 0, 1]) }, { ranges: ranges([0, -1, 0, 1]) },
    { ranges: ranges([0, 0, 0, 7]) }, // in the middle of a surrogate pair
    { ranges: ranges([0, 0, 0, 9]) }, // past the last character before CRLF
    { ranges: ranges([0, 0, 4, 0]) }, { ranges: ranges([2, 0, 1, 0]) },
    { ranges: ranges([0, 0, 1, 3], [1, 1, 2, 0]) }, { ranges: ranges(...actual, [3, 0, 3, 6]) },
  ]) h.send({ ...update, ...bad });
  await inspect([[1, []]]);
  h.send(update);
  await inspect([[1, actual]], [[1, actual]]);
  h.send({ type: 'close', path: doc.path });
  h.send(update);
  await inspect([]);
  h.send({ ...doc, tabId: 'current' });
  await inspect([[1, []]]);
  await h.stop();
});

test('provider-backed editor ranges check tab, URI, model and changing version', async t => {
  const { h, tabs, inspect } = await setup(t, resolve('test/virtual-fixture'));
  h.command('test.virtual');
  const open = await h.next('virtualDocument');
  const { uri, model, version } = open;
  const tab = { kind: 'virtual', id: 'provider', title: 'notes.txt', uri };
  const first = [[0, 10, 0, 12]];
  const update = { type: 'visibleRanges', tabId: tab.id, uri, model, version, ranges: ranges(...first) };
  h.send(update);
  tabs(tab);
  h.result(open);
  await h.message();
  await inspect([[1, first]]);
  h.command('test.virtualChange');
  const refresh = await h.next('virtualDocument');
  const last = [[1, 0, 1, 7]];
  const next = { ...update, version: refresh.version, ranges: ranges(...last) };
  for (const bad of [
    { version }, { model: model + 1 }, { model: undefined }, { uri: uri + 'other' },
    { path: 'virtual:' + uri }, { tabId: 'other' },
  ]) h.send({ ...next, ...bad });
  await inspect([[1, first]]);
  h.send(next);
  h.send(next);
  await inspect([[1, last]], [[1, last]]);
  tabs({ ...tab, id: 'replacement' });
  h.send(next);
  await inspect([[1, []]]);
  h.send({ ...next, tabId: 'replacement' });
  await inspect([[1, last]], [[1, last]]);
  tabs();
  h.send(next);
  await inspect([]);
  await h.stop();
});

test('legacy path-only editors keep the unmeasured whole-document fallback', async t => {
  const { h, inspect, doc, viewport } = await setup(t);
  h.send(doc);
  h.send({ ...viewport, tabId: 'unknown', ranges: [] });
  await inspect([[1, [[0, 0, 3, 5]]]]);
  await h.stop();
});
