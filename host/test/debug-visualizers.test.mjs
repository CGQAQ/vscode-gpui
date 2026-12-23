import assert from 'node:assert/strict';
import test from 'node:test';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function setup(t) {
  const info = project(t);
  const counter = resolve('../examples/counter-debug');
  const file = join(info.root, 'demo.counter');
  mkdirSync(join(info.root, '.vscode'));
  copyFileSync(join(counter, '.vscode/launch.json'), join(info.root, '.vscode/launch.json'));
  copyFileSync(join(counter, 'demo.counter'), file);
  const h = await launch(t, info, counter, resolve('test/debug-visualizer'));
  const action = (action, args) => h.send({ type: 'debug', action, file, ...args });
  async function until(kind, matches = () => true) {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && matches(update)) return update;
    }
  }
  const first = async parent => (await until('variables', u => u.parent === parent)).items[0];
  action('start');
  h.result(await h.next('pick'), 0);
  const { context } = await until('stack');
  const local = await first(1);
  assert.ok(local.visualizer);
  const choose = async () => {
    action('visualize', { context, id: local.visualizer });
    const picker = await h.next('pick');
    assert.equal(picker.title, 'Visualize count');
    assert.deepEqual(picker.items.map(i => i.label), ['Digit tree', 'Inspect context']);
    return picker;
  };
  return { h, action, first, until, context, local, choose };
}

test('debug visualizers activate on demand, execute a command and resolve an editable tree', async t => {
  const { h, action, first, context, local, choose } = await setup(t);
  h.result(await choose(), 1);
  assert.deepEqual(await h.message(), {
    active: true, frameId: 7, threadId: 1,
    variable: { name: 'count', evaluateName: 'count', value: '0', type: 'number', variablesReference: 0 },
  });
  h.result(await choose(), 0);
  const root = await first(1);
  assert.equal(root.name, 'Digits of count');
  assert.equal(root.reference, root.visualization);
  assert.ok(root.reference < 0);
  assert.equal(root.editable, false);
  action('variables', { context, id: root.reference });
  const decimal = await first(root.reference);
  assert.equal(decimal.name, 'Decimal');
  const units = await first(decimal.reference);
  assert.equal(units.name, 'Units');
  assert.equal(units.editable, true);
  action('editVisualization', { context, id: units.visualization });
  const change = await h.next('pick');
  assert.equal(change.initialValue, '0');
  h.result(change, '9');
  assert.equal((await first(decimal.reference)).value, '9');
  action('resetVisualization', { context, id: root.visualization });
  assert.deepEqual(await first(1), local);
  h.result(await choose(), 0);
  assert.equal((await first(1)).value, '0');
  h.command('digits.removeTree');
  assert.deepEqual(await first(1), local);
  await h.stop();
});

test('unregister and step dismiss pending visualizer choices and ignore stale responses', async t => {
  const { h, action, first, until, local, choose } = await setup(t);
  const picker = await choose();
  action('next');
  assert.equal((await h.next('dismissPick')).requestId, picker.requestId);
  h.result(picker, 0);
  const { context } = await until('stack');
  const next = await first(1);
  assert.equal(next.value, '2');
  assert.notEqual(next.visualizer, local.visualizer);
  action('visualize', { context, id: next.visualizer });
  const later = await h.next('pick');
  h.command('digits.removeProvider');
  assert.equal((await h.next('dismissPick')).requestId, later.requestId);
  h.result(later, 1);
  const original = await first(1);
  assert.equal(original.name, 'count');
  assert.equal(original.visualizer, undefined);
  await h.stop();
});
