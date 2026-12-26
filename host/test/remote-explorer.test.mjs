import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const places = resolve('test/remote-explorer-fixture'), plain = resolve('test/remote-plain-fixture');
const CONTAINER = 'workbench.view.remote', HELP = '~remote.helpPanel', SHOW = 'workbench.action.remoteExplorer.show.';
const inside = primary => primary.filter(view => view.container === CONTAINER);
const names = event => inside(event.primary).map(view => view.viewId);
const choices = event => event.containers.find(({ id }) => id === CONTAINER)?.choices?.map(({ title, chosen }) => title + (chosen ? ' *' : ''));

/** The views as soon as they fit. */
async function views(h, fits) {
  for (;;) {
    const event = await h.next('secondaryViews');
    if (fits(event)) return event;
  }
}

test('Remote Explorer shows the computers of one kind', async t => {
  const h = await launch(t, project(t), places, plain);
  const start = await views(h, event => inside(event.primary).length);
  const container = start.containers.find(({ id }) => id === CONTAINER);
  assert.deepEqual([container.title, container.art.iconId], ['Remote Explorer', 'remote-explorer']);
  // Without a choice all of them are there. A view without the proposal isn't.
  assert.deepEqual(names(start),
    ['places.moon', 'places.jar', 'places.moon.ports', 'places.jar.files', 'places.moon.files', HELP, 'places.log']);
  assert.ok(inside(start.primary).every(view => view.fixed));
  assert.equal(inside(start.primary).find(view => view.viewId === HELP).collapsed, true);
  assert.deepEqual(choices(start), ['Moons', 'Jars']);

  h.command(SHOW + 'moon');
  const moon = await views(h, event => choices(event)?.includes('Moons *'));
  assert.deepEqual(names(moon), ['places.moon', 'places.moon.ports', 'places.moon.files', HELP, 'places.log']);
  // A view of another kind changes the choice.
  h.command('places.jar.files.focus');
  const jar = await views(h, event => choices(event)?.includes('Jars *'));
  assert.deepEqual(names(jar), ['places.jar', 'places.jar.files', HELP, 'places.log']);
  h.command(CONTAINER);
  assert.equal((await h.next('showViews')).id, CONTAINER);
  await h.stop();
});

test('a choice comes back, and a kind that appears later can be chosen', async t => {
  const p = project(t);
  const h = await launch(t, p, places);
  await views(h, event => choices(event)?.length === 2);
  h.command(SHOW + 'jar');
  await views(h, event => choices(event)?.includes('Jars *'));
  h.command('places.lateNow');
  assert.deepEqual(choices(await views(h, event => choices(event)?.length === 3)), ['Moons', 'Jars *', 'Late']);
  await h.stop();
  const again = await launch(t, p, places);
  const start = await views(again, event => choices(event));
  assert.deepEqual(choices(start), ['Moons', 'Jars *']);
  await again.stop();
});

test('help leads to the pages of extensions', async t => {
  const h = await launch(t, project(t), places, plain);
  const start = await views(h, event => inside(event.primary).length);
  const help = inside(start.primary).find(view => view.viewId === HELP);
  h.send({ type: 'showContributedView', extensionId: help.extensionId, viewId: HELP, tree: true });
  let tree;
  do ({ tree } = await h.next('tree')); while (tree.id !== HELP || !tree.rows.length);
  assert.deepEqual(tree.rows.map(row => row.label), ['Get Started', 'Read Documentation', 'Review Issues', 'Report Issue']);
  const press = label => h.send({ type: 'treeAction', action: 'open', id: HELP, version: tree.version, handle: tree.rows.find(row => row.label === label).handle });
  // Only one extension has issues, so nothing asks. Its address comes from a command.
  press('Review Issues');
  assert.match(JSON.stringify(await h.next('openExternal')), /https:\/\/places\.test\/issues/);
  press('Read Documentation');
  const list = await h.next('pick');
  assert.deepEqual(list.items.map(({ label, description }) => [label, description]),
    [['Places', 'https://places.test/read'], ['Plain Places', 'https://plain.test/read']]);
  h.result(list, [list.items[1].handle]);
  assert.match(JSON.stringify(await h.next('openExternal')), /https:\/\/plain\.test\/read/);
  await h.stop();
});
