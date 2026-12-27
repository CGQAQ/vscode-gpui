import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

const fixture = resolve('test/builtin-views-fixture');
const extensionId = 'fixture.builtin-views';

test('views name the built-in container that shows them, and start closed in most', async t => {
  const h = await launch(t, project(t), fixture);
  const { views, primary, containers, declared } = await h.next('secondaryViews');
  assert.deepEqual([views, containers], [[], []]);
  const shape = ({ viewId, container, collapsed, hidden, size }) =>
    [viewId.slice(6), container, !!collapsed, !!hidden, size];
  const explorer = 'workbench.view.explorer', testing = 'workbench.view.extension.test';
  assert.deepEqual(primary.map(shape), [
    ['scripts', explorer, true, false, undefined],
    ['page', explorer, true, false, undefined],
    ['extra', explorer, true, true, undefined],
    // Only an extension's own container has initial sizes.
    ['branches', 'workbench.view.scm', true, false, undefined],
    ['points', 'workbench.view.debug', true, false, undefined],
    ['results', testing, false, false, undefined],
    ['closed', testing, true, false, undefined],
    // Views in a container that nobody declared go to Explorer.
    ['lost', explorer, true, false, undefined],
    // The one for Remote Explorer needs a proposed API.
  ]);
  assert.ok(declared.includes('guest.never') && !primary.some(view => view.viewId === 'guest.remote'));
  h.command(testing);
  const { type, id } = await h.next('nativeCommand');
  assert.deepEqual([type, id], ['nativeCommand', testing]);
  await h.stop();
});

test('views next to built-in ones hear when they are visible', async t => {
  const h = await launch(t, project(t), fixture);
  for (const viewId of ['guest.scripts', 'guest.branches']) {
    h.send({ type: 'showContributedView', extensionId, viewId, tree: true });
    for (let tree; tree?.id !== viewId || !tree.rows.length;) ({ tree } = await h.next('tree'));
  }
  const report = async tree => {
    h.send({ type: 'panelFocus', tree, secondaryTree: [] });
    h.command('guest.report');
    return JSON.parse((await h.next('message')).text);
  };
  await report([]);
  assert.deepEqual(await report(['guest.scripts']), [['guest.scripts', true]]);
  assert.deepEqual((await report(['guest.branches'])).sort(), [['guest.branches', true], ['guest.scripts', false]]);
  await h.stop();
});
