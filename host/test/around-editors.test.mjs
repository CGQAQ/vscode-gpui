import assert from 'node:assert/strict';
import { cpSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import test from 'node:test';
import { isDeepStrictEqual } from 'node:util';
import { launch, project } from './helpers.mjs';

const names = items => items.map(item => item.id?.split('.')[1] ?? [item.title, names(item.children)]);

async function open(t, extension = resolve('test/around-fixture')) {
  const p = project(t);
  const h = await launch(t, p, extension);
  await h.next('menus');
  const path = join(p.root, 'notes.txt');
  h.send({ type: 'document', path, active: true, version: 1, languageId: 'plaintext', text: 'one\ntwo\n' });
  const menus = await h.next('menus');
  const tab = { id: 'text:1', kind: 'text', path, title: 'notes.txt', languageId: 'plaintext',
    groupId: 1, editorIndex: 0, groupCount: 1, groupSize: 1, pinned: false, preview: false, dirty: false };
  return { h, p, path, menus, tab };
}

test('the button that runs a file has all commands for it in one split item', async t => {
  const { h, path, menus } = await open(t);
  const [run, ...rest] = menus.title;
  assert.deepEqual(rest, []);
  assert.deepEqual([run.title, run.split, run.group, run.iconId], ['Run or Debug...', true, 'navigation', 'debug-run']);
  assert.equal(run.icon.length, 1);
  assert.deepEqual(names(run.children), ['run', 'debug']);
  assert.equal(run.children[0].iconId, 'play');
  // With Alt, the first one builds.
  assert.deepEqual(run.children.map(item => item.alt?.id), ['around.build', undefined]);
  const press = command => h.send({ type: 'editorTitleCommand', command, groupId: 1, resource: path, mask: 1 });
  press('around.link');
  press('around.debug');
  assert.deepEqual(await h.message(), ['debug', 'notes.txt', { groupId: 1 }]);
  press('around.build');
  assert.deepEqual(await h.message(), ['build', 'notes.txt', { groupId: 1 }]);
  await h.stop();
});

test('the menu beside a line knows its number', async t => {
  const { h, menus, tab } = await open(t);
  assert.equal(menus.lines, true);
  const ask = async line => {
    h.send({ type: 'lineMenu', id: line, tab, line });
    const { id, items } = await h.next('lineMenu');
    assert.equal(id, line);
    return names(items);
  };
  assert.deepEqual(await ask(1), ['line']);
  assert.deepEqual(await ask(2), ['line', 'second']);
  // It is no longer there for another line.
  h.send({ type: 'lineCommand', tab, line: 1, command: 'around.second' });
  h.send({ type: 'lineCommand', tab, line: 2, command: 'around.second' });
  assert.deepEqual(await h.message(), ['second', { lineNumber: 2, uri: 'notes.txt' }]);
  await h.stop();
});

test('copies and links have menus inside others', async t => {
  const { h, menus, tab } = await open(t);
  assert.deepEqual(names(menus.editor), [['Share', ['link']], ['Copy As', ['quote']]]);
  h.send({ type: 'tabMenu', id: 1, tab });
  assert.deepEqual(names((await h.next('tabMenu')).items), [['Share', ['link']]]);
  assert.equal(menus.explorer, true);
  await h.stop();
});

test('the menu bar has ways to share and to copy', async t => {
  const { h, p, menus } = await open(t);
  // The keyboard is in no text there, which is the last of the states.
  const shown = items => names(items.filter(item => item.visible & (1 << 12)));
  assert.deepEqual([shown(menus.bar.share), shown(menus.bar.copy)], [['link'], ['quote']]);
  h.send({ type: 'document', path: join(p.root, 'notes.log'), active: true, version: 1, languageId: 'log', text: 'one\n' });
  let bar;
  do ({ bar } = await h.next('menus')); while (bar.copy.length);
  assert.deepEqual(shown(bar.share), ['link']);
  await h.stop();
});

test('each side of a comparison has its own buttons', async t => {
  const { h, p, tab } = await open(t);
  const uri = name => pathToFileURL(join(p.root, name)).href;
  const old = 'code-gpui-head:' + uri('new.txt').slice('file:'.length);
  const diff = { ...tab, id: 'diff:1', kind: 'diff', path: undefined, original: old, modified: uri('new.txt') };
  const place = (side, text, more) => ({ key: 'diff:1 ' + side, name: 'editor/content', tab: diff, side, text, focused: false, ...more });
  const sides = [place('original', old), place('modified', uri('new.txt'))];
  h.send({ type: 'menuPlaces', places: sides });
  let found;
  do found = (await h.next('menus')).places.map(place => names(place.items)); while (found.length !== 2);
  assert.deepEqual(found, [['accept', 'restore'], ['accept']]);
  h.send({ type: 'placeCommand', place: sides[1], command: 'around.restore' });
  h.send({ type: 'placeCommand', place: sides[0], command: 'around.restore' });
  assert.deepEqual(await h.message(), ['restore', 'git:new.txt']);
  // In a list of files, the conditions are about the file.
  const page = { ...tab, id: 'changes:1', kind: 'changes', path: undefined, files: [[old, uri('new.txt')]] };
  const listed = place('original', old, { tab: page, uri: uri('new.txt') });
  h.send({ type: 'placeCommand', place: listed, command: 'around.accept' });
  assert.deepEqual(await h.message(), ['accept', 'git:new.txt']);
  // Git of another computer knows the file by its path there.
  for (const [address, path] of [['/c%3A/work/a%20b.txt', 'c:\\work\\a b.txt'], ['/work/new.txt', '/work/new.txt']]) {
    const far = place('original', 'code-gpui-head://%21test%2Bbox' + address);
    h.send({ type: 'placeCommand', place: far, command: 'around.accept' });
    assert.equal((await h.message())[0], 'accept');
    h.send({ type: 'command', id: 'around.where', args: [] });
    assert.deepEqual(await h.message(), ['git', '', { path, ref: 'HEAD' }]);
  }
  await h.stop();
});

test('buttons in editors follow what is on the screen', async t => {
  const { h, p, menus, tab } = await open(t);
  assert.deepEqual(menus.fills, ['editor/content', 'multiDiffEditor/resource/title']);
  assert.deepEqual(menus.places, []);
  const text = { key: 'text:1 ', name: 'editor/content', tab, focused: true };
  const page = { ...tab, id: 'changes:1', kind: 'multiDiff', path: undefined };
  const file = name => {
    const uri = pathToFileURL(join(p.root, name)).href;
    return { key: 'changes:1 ' + uri, name: 'multiDiffEditor/resource/title', tab: page, uri };
  };
  h.send({ type: 'menuPlaces', places: [text, file('a.txt'), file('b.log')] });
  // Menus are sent for other reasons, too.
  const shown = async wanted => {
    let found;
    do found = (await h.next('menus')).places.map(place => names(place.items));
    while (!isDeepStrictEqual(found, wanted));
  };
  await shown([['accept'], ['viewed', 'ignore'], []]);
  h.send({ type: 'command', id: 'around.ask', args: [] });
  await shown([['accept', 'reject'], ['viewed', 'ignore'], []]);
  h.send({ type: 'placeCommand', place: file('b.log'), command: 'around.viewed' });
  h.send({ type: 'placeCommand', place: file('a.txt'), command: 'around.viewed' });
  assert.deepEqual(await h.message(), ['viewed', 'a.txt']);
  h.send({ type: 'placeCommand', place: text, command: 'around.accept' });
  assert.deepEqual(await h.message(), ['accept', 'notes.txt']);
  h.send({ type: 'command', id: 'around.finish', args: [] });
  await shown([[], ['viewed', 'ignore'], []]);
  await h.stop();
});

test('menus of proposals need them', async t => {
  const p = project(t);
  cpSync(resolve('test/around-fixture'), p.dir, { recursive: true });
  const file = join(p.dir, 'package.json');
  const { enabledApiProposals, ...manifest } = JSON.parse(readFileSync(file, 'utf8'));
  assert.equal(enabledApiProposals.length, 3);
  writeFileSync(file, JSON.stringify(manifest));
  const { h, menus } = await open(t, p.dir);
  assert.deepEqual(menus.fills, []);
  assert.deepEqual(names(menus.editor), [['Copy As', ['quote']]]);
  assert.deepEqual([names(menus.bar.share), names(menus.bar.copy)], [[], ['quote']]);
  await h.stop();
});
