import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

const fixture = resolve('test/panel-containers-fixture');
const extensionId = 'fixture.panel-containers';
const place = id => 'workbench.view.extension.' + id;

test('the panel gets its own views, and a condition brings a container', async t => {
  const h = await launch(t, project(t), fixture);
  const first = await h.next('secondaryViews');
  const views = ({ panel }) => panel.map(({ viewId, container }) => [viewId, container]);
  assert.deepEqual([first.views, first.primary], [[], []]);
  assert.deepEqual(first.containers.map(({ id, title }) => [id, title]),
    [[place('wide'), 'Wide'], [place('page'), 'Page Box'], [place('later'), 'Later']]);
  const usual = [
    ['wide.left', place('wide')], ['wide.right', place('wide')], ['wide.more', place('wide')],
    ['wide.extra', place('wide')], ['page.view', place('page')],
  ];
  assert.deepEqual(views(first), usual);
  assert.deepEqual([first.panel[0].size, first.panel[2].collapsed, first.panel[3].hidden], [2, true, true]);
  assert.deepEqual(first.panel[4].actions.map(({ id }) => id), ['wide.count']);
  h.command(place('later'));
  assert.match((await h.next('error')).text, /container is unavailable/);
  h.command('wide.later');
  assert.deepEqual(views(await h.next('secondaryViews')), [...usual, ['later.list', place('later')]]);
  h.command(place('later'));
  assert.equal((await h.next('showViews')).id, place('later'));
  h.command('wide.never');
  assert.deepEqual(views(await h.next('secondaryViews')), usual);
  await h.stop(/Error: View container is unavailable/);
});

test('lists and pages of the panel hear whether they are visible', async t => {
  const h = await launch(t, project(t), fixture);
  h.send({ type: 'showContributedView', extensionId, viewId: 'wide.left', tree: true });
  await h.next('tree');
  h.send({ type: 'showContributedView', extensionId, viewId: 'page.view', tree: false });
  const { id } = await h.next('panel');
  const report = async message => {
    h.send({ type: 'panelFocus', id: null, tree: [], secondaryTree: [], sidebar: [], secondary: [], ...message });
    h.command('wide.report');
    return JSON.parse((await h.next('message')).text).sort();
  };
  await report({ below: [], belowTree: ['wide.left'] });
  assert.deepEqual(await report({ below: [id], belowTree: [] }), [['page.view', true], ['wide.left', false]]);
  assert.deepEqual(await report({ below: [], belowTree: ['wide.left'] }), [['page.view', false], ['wide.left', true]]);
  h.command('page.showQuietly');
  assert.deepEqual(await h.next('reveal'), { type: 'reveal', id, preserveFocus: true });
  await h.stop();
});
