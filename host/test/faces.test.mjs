import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const fixture = resolve('test/faces-fixture');

/** Two files beside each other. The first one is the active one. */
async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const next = async (type, check) => {
    for (;;) {
      const event = await h.next(type);
      if (check(event)) return event;
    }
  };
  const texts = ['a.txt', 'b.txt'].map(name => {
    const path = join(p.root, name);
    writeFileSync(path, 'one\ntwo\nthree');
    return { type: 'document', path, languageId: 'plaintext', version: 1, text: 'one\ntwo\nthree' };
  });
  const show = (active, groups) => h.send({ type: 'tabs', active,
    tabs: texts.map(({ path }, index) => ({ id: 'tab' + index, kind: 'text', title: path.slice(-5), path, uri: fileUri(path) })),
    groups: groups.map((indices, index) => ({ id: index + 1, active: indices[0], indices })) });
  for (const [index, doc] of texts.entries()) h.send({ ...doc, tabId: 'tab' + index, active: index === 0 });
  show(0, [[0], [1]]);
  return { h, texts, next, show };
}

const places = ({ resource, controllers, others }) => Object.fromEntries(
  [{ resource, controllers }, ...others].map(({ resource, controllers }) => [resource?.slice(-5), controllers[0]?.ranges]));

test('every text in sight has commenting ranges, and new discussions', async t => {
  const { h, texts, next, show } = await setup(t);
  const both = await next('reviewComments', event => event.others[0]?.controllers[0]?.ranges.length && event.controllers[0].ranges.length);
  const whole = [[0, 0, 2, 0]];
  assert.deepEqual(places(both), { 'a.txt': whole, 'b.txt': whole });
  assert.equal(both.path, texts[0].path);
  assert.equal(both.others[0].path, texts[1].path);

  // A discussion can start in the editor without the keyboard.
  const uri = fileUri(texts[1].path);
  const create = { type: 'reviewComment', op: 'create', controller: both.controllers[0].handle, uri, range: [2, 0, 2, 0] };
  h.send(create);
  const { threads } = await next('reviewComments', event => event.threads.some(thread => thread.draft));
  assert.equal(threads.find(thread => thread.draft).uri, uri);

  // Another text there gets ranges of its own, and nobody asks about hidden ones.
  h.send({ ...texts[1], tabId: 'tab1', active: false, version: 2, text: 'one\ntwo\nthree\nfour' });
  const longer = await next('reviewComments', event => event.others[0]?.controllers[0].ranges[0]?.[2] === 3);
  assert.deepEqual(places(longer)['a.txt'], whole);
  h.command('faces.asked');
  assert.deepEqual((await h.message()).sort(), ['a.txt', 'b.txt', 'b.txt']);
  show(1, [[1, 0]]);
  const one = await next('reviewComments', event => !event.others.length && event.controllers[0]?.ranges.length);
  assert.deepEqual(places(one), { 'b.txt': [[0, 0, 3, 0]] });
  await h.stop();
});

test('faces of authors and pictures of reactions are files, or are read', async t => {
  const { h, next } = await setup(t);
  const { id, data } = await next('reviewPicture', () => true);
  assert.match(Buffer.from(data.split(',')[1], 'base64').toString(), /^<svg.*#8957e5/);
  const { threads } = await next('reviewComments', event => event.others.length && event.threads.every(thread => thread.expanded && thread.comments[0].face));
  const face = { path: join(fixture, 'face.svg') }, dot = { path: join(fixture, 'dot.svg') };
  const same = (one, other) => assert.equal(JSON.stringify(one).toLowerCase(), JSON.stringify(other).toLowerCase());
  for (const thread of threads) {
    const [ada, lin, bo] = thread.comments;
    same([ada.face, lin.face, bo.face, thread.face], [face, { loaded: id }, undefined, face]);
    same(ada.reactions.map(({ label, count, picture }) => [label, count, picture]), [['Agree', 2, dot], ['Laugh', 0, undefined]]);
  }
  await h.stop();
});

test('rows of Source Control have icons for light and dark themes', async t => {
  const { h, next } = await setup(t);
  h.send({ type: 'scm', op: 'open' });
  const { provider } = await next('scm', event => event.provider?.groups.length);
  const { resources } = provider.groups[0];
  const glyph = ({ glyph }) => [glyph.id, glyph.color];
  const dot = icon => assert.match(icon.picture[0], /dot\.svg$/);
  const [a, b, c, d, e] = resources.map(row => row.icons);
  assert.deepEqual(a.map(glyph), [['pass', 'testing.iconPassed'], ['pass', 'testing.iconPassed']]);
  dot(b[0]);
  assert.deepEqual(glyph(b[1]), ['warning', undefined]);
  c.forEach(dot);
  assert.equal(d, undefined);
  // Nothing is loaded from the network for a row.
  assert.deepEqual(e, [null, null]);
  await h.stop();
});
