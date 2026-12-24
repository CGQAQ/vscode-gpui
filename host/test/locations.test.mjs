import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const path = join(p.root, 'a.txt');
  const h = await launch(t, p, resolve('test/locations-fixture'));
  h.send({
    type: 'document', languageId: 'plaintext', path, version: 1, text: 'one two\nthree-four\n',
    active: true, dirty: false, activePosition: { line: 0, character: 1 },
  });
  const ask = async (feature, line, character, opts) => {
    h.send({ type: 'language', feature, path, version: 1, position: { line, character }, ...opts });
    return h.next('lookup');
  };
  const place = (name, line, from = 0) => {
    const range = { start: { line, character: from }, end: { line, character: from + 3 } };
    return { targetUri: fileUri(join(p.root, name)), targetRange: range, targetSelectionRange: range };
  };
  return { h, ask, path, place, places: [place('a.txt', 7), place('b.txt', 2, 1), place('b.txt', 4)] };
}

test('places come sorted and once, with the first answer marked and the word for messages', async t => {
  const { h, ask, places } = await fixture(t);
  const found = await ask('definition', 0, 1, { ask: 5 });
  assert.equal(found.ask, 5);
  assert.equal(found.word, 'one');
  assert.deepEqual(found.links, places);
  assert.equal(found.best, 2);
  assert.equal((await ask('definition', 1, 7)).word, 'four');
  assert.equal((await ask('declaration', 0, 3)).word, 'one');
  assert.deepEqual((await ask('declaration', 0, 3)).links, []);
  await h.stop();
});

test('Go to References leaves out the declaration when one use remains', async t => {
  const { h, ask, place } = await fixture(t);
  assert.deepEqual((await ask('references', 0, 1)).links, [place('a.txt', 0), place('b.txt', 0)]);
  assert.deepEqual((await ask('references', 0, 1, { compact: true })).links, [place('b.txt', 0)]);
  assert.equal((await ask('references', 1, 1, { compact: true })).links.length, 3);
  await h.stop();
});

test('a request for places can be stopped and then has no answer', async t => {
  const { h, ask, path } = await fixture(t);
  h.send({ type: 'language', feature: 'typeDefinition', path, version: 1, position: { line: 0, character: 1 }, ask: 8 });
  assert.equal(await h.message(), 'looks');
  h.send({ type: 'cancelPlaces', ask: 7 });
  h.send({ type: 'cancelPlaces', ask: 8 });
  assert.equal(await h.message(), 'stopped');
  assert.equal((await ask('definition', 0, 1, { ask: 9 })).ask, 9);
  await h.stop();
});

test('extensions read the results of a search as text', async t => {
  const { h, ask } = await fixture(t);
  await ask('definition', 0, 1);
  for (const [value, told] of [['a.txt\n  1,1: one\n\n', 'a.txt\n  1,1: one\n\n'], [null, 'none']]) {
    h.command('locations.results');
    h.result(await h.next('searchResults'), value);
    assert.equal(await h.message(), told);
  }
  await h.stop();
});

test('extensions show places with the commands of VS Code', async t => {
  const { h, ask, path, places } = await fixture(t);
  await ask('definition', 0, 1);
  const run = async (name, type = 'showLocations') => {
    h.command('locations.' + name);
    const { requestId, type: _, ...event } = await h.next(type);
    h.result({ requestId }, null);
    assert.equal(await h.message(), 'done');
    return event;
  };
  const from = { path, position: { line: 1, character: 2 } };
  assert.deepEqual(await run('show'), { ...from, links: places, best: 2, peek: true });
  assert.deepEqual(await run('peek'), { ...from, links: [], best: 0, multiple: 'goto', peek: true });
  assert.deepEqual(await run('go'), {
    ...from, links: places.slice(2), best: 0, multiple: 'gotoAndPeek', noResults: 'Nothing here', peek: false,
  });
  assert.equal((await run('goPeek')).peek, true);
  assert.deepEqual(await run('find', 'findReferences'), from);
  h.command('locations.remote');
  assert.match(await h.message(), /Cannot show locations of remote:/);
  h.command('locations.wrong');
  assert.match(await h.message(), /Expected a list of locations/);
  h.command('locations.show');
  h.result(await h.next('showLocations'), null, false);
  assert.match(await h.message(), /Cannot open/);
  await h.stop();
});
