import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

const fixture = resolve('test/view-containers-fixture');
const extensionId = 'fixture.view-containers';
const place = id => 'workbench.view.extension.' + id;
const arrives = async (h, id) => {
  for (;;) {
    const { tree } = await h.next('tree');
    if (tree.id === id && tree.rows.length) return tree;
  }
};
const show = (h, viewId, tree = true) => h.send({ type: 'showContributedView', extensionId, viewId, tree });

test('containers carry their pictures, and views say where and how they start', async t => {
  const h = await launch(t, project(t), fixture);
  const { views, primary, panel, containers, declared } = await h.next('secondaryViews');
  assert.deepEqual(containers.map(({ id, title }) => [id, title]), [
    [place('tool-box'), 'Tool Box'], [place('tool-single'), 'Single'],
    [place('tool-none'), 'Nothing here'], [place('tool-aside'), 'Aside'], [place('tool-below'), 'Below'],
  ]);
  assert.deepEqual(containers[0].art, { root: 0, path: 'box.svg' });
  assert.equal(containers[1].art.iconId, 'beaker');
  const shape = ({ viewId, container, collapsed, hidden, size }) =>
    [viewId, container?.replace(place(''), ''), !!collapsed, !!hidden, size];
  assert.deepEqual(primary.map(shape), [
    ['box.files', 'tool-box', false, false, 2],
    ['box.page', 'tool-box', true, false, undefined],
    ['box.late', 'tool-box', true, false, undefined],
    ['box.extra', 'tool-box', false, true, undefined],
    ['single.list', 'tool-single', false, false, undefined],
    ['box.inside', 'workbench.view.explorer', true, false, undefined],
  ]);
  const page = primary.find(view => view.viewId === 'box.page');
  assert.deepEqual([page.context, page.art.iconId], ['Web Tools', 'globe']);
  assert.deepEqual(views.map(shape), [
    ['aside.first', 'tool-aside', false, false, undefined], ['aside.second', 'tool-aside', false, false, undefined],
  ]);
  assert.deepEqual(panel.map(shape), [['below.list', 'tool-below', false, false, undefined]]);
  assert.ok(declared.includes('box.never'));
  const titles = new Map(h.ready.extensions[0].commands.map(({ id, title }) => [id, title]));
  assert.equal(titles.get(place('tool-box')), 'View: Show Tool Box');
  await h.stop();
});

test('commands open containers and change views', async t => {
  const h = await launch(t, project(t), fixture);
  h.command(place('tool-box'));
  assert.equal((await h.next('showViews')).id, place('tool-box'));
  h.command(place('tool-below'));
  assert.equal((await h.next('showViews')).id, place('tool-below'));
  h.command('single.list.open');
  await arrives(h, 'single.list');
  for (const op of ['toggleVisibility', 'removeView', 'resetViewLocation']) {
    h.command('box.page.' + op);
    assert.deepEqual(await h.next('viewCommand'), { type: 'viewCommand', viewId: 'box.page', op });
  }
  // Only the window knows where a container is.
  h.command(place('tool-box.resetViewContainerLocation'));
  const reset = await h.next('nativeCommand');
  assert.equal(reset.id, place('tool-box.resetViewContainerLocation'));
  h.result(reset);
  h.command(place('tool-none'));
  assert.match((await h.next('error')).text, /container is unavailable/);
  await h.stop(/Error: View container is unavailable/);
});

test('a container that nobody has cannot return to its place', async t => {
  const h = await launch(t, project(t), fixture);
  h.command(place('nobody.resetViewContainerLocation'));
  h.result(await h.next('nativeCommand'), undefined, false);
  assert.match((await h.next('error')).text, /container is unavailable: .*nobody$/);
  await h.stop(/Error: View container is unavailable/);
});

test('a view without a provider says so quietly and hears about a later one', async t => {
  const h = await launch(t, project(t), fixture);
  show(h, 'box.late');
  assert.equal((await h.next('viewOpenFailed')).viewId, 'box.late');
  h.command('box.register');
  assert.equal((await h.next('viewProvided')).viewId, 'box.late');
  show(h, 'box.late');
  const { tree } = await h.next('tree');
  assert.equal(tree.id, 'box.late');
  await h.stop();
});

test('several views of a side bar are visible at once, with a description and a badge each', async t => {
  const h = await launch(t, project(t), fixture);
  const open = id => {
    show(h, id);
    return arrives(h, id);
  };
  const files = await open('box.files');
  assert.deepEqual([files.title, files.description, files.badge], ['Files', undefined, undefined]);
  await open('box.extra');
  const report = async message => {
    h.send({ type: 'panelFocus', ...message });
    h.command('box.report');
    return JSON.parse((await h.next('message')).text).sort();
  };
  assert.deepEqual(await report({ tree: ['box.files', 'box.extra'], secondaryTree: [] }),
    [['box.extra', true], ['box.files', true]]);
  assert.deepEqual(await report({ tree: ['box.files'], secondaryTree: ['box.extra'] }), []);
  assert.deepEqual(await report({ tree: ['box.files'], secondaryTree: [] }), [['box.extra', false]]);
  h.command('box.label');
  for (;;) {
    const { tree } = await h.next('tree');
    if (!tree.badge) continue;
    assert.deepEqual([tree.title, tree.description, tree.badge], ['Files', 'on disk', { value: 4, tooltip: '4 changed files' }]);
    break;
  }
  await h.stop();
});
