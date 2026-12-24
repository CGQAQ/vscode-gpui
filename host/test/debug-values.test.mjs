import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { describe, resolveLazy } from '../src/debug/values.mjs';
import { launch, project } from './helpers.mjs';

const extension = resolve('../examples/counter-debug');

// Start the example debugger. It stops on the first line.
async function setup(t, settings = {}) {
  const info = project(t);
  const path = join(info.root, 'demo.counter');
  mkdirSync(join(info.root, '.vscode'));
  copyFileSync(join(extension, '.vscode/launch.json'), join(info.root, '.vscode/launch.json'));
  copyFileSync(join(extension, 'demo.counter'), path);
  writeFileSync(join(info.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, info, extension);
  const updates = [];
  const action = (action, data = {}) => h.send({ type: 'debug', action, file: path, ...data });
  async function until(kind, matches = () => true) {
    for (;;) {
      const index = updates.findIndex(u => u.kind === kind && matches(u));
      if (index >= 0) return updates.splice(index, 1)[0];
      updates.push((await h.next('debug')).update);
    }
  }
  const values = async parent => (await until('variables', u => u.parent === parent)).items;
  action('start');
  h.result(await h.next('pick'), 0);
  const { context } = await until('stack');
  const locals = await values(1);
  const program = async () => {
    action('variables', { context, id: 2 });
    return values(2);
  };
  return { h, path, action, until, context, locals, program, values };
}

test('values have a type, a name in the program and a real value behind a lazy one', async t => {
  const { h, action, context, locals, program, values } = await setup(t);
  assert.deepEqual(locals.map(({ name, type, evaluateName, editable }) => [name, type, evaluateName, editable]),
    [['count', 'number', 'count', true], ['program', 'object', 'program', false]]);
  const before = (await program())[1];
  assert.deepEqual([before.name, before.lazy, before.reference, before.editable], ['next', true, 0, false]);
  action('lazy', { context, parent: 2, index: 1 });
  const [line, next] = await values(2);
  assert.equal(line.value, '1');
  assert.deepEqual([next.name, next.value, next.evaluateName, next.lazy], ['next', 'add 2', 'program.next', undefined]);
  await h.stop();
});

test('lazy values come at once with a setting or for a screen reader', async t => {
  for (const settings of [
    { 'debug.autoExpandLazyVariables': 'on' },
    { 'editor.accessibilitySupport': 'on' },
  ]) {
    const { h, program } = await setup(t, settings);
    assert.equal((await program())[1].value, 'add 2');
    await h.stop();
  }
  const { h, program } = await setup(t, { 'editor.accessibilitySupport': 'on', 'debug.autoExpandLazyVariables': 'off' });
  assert.equal((await program())[1].lazy, true);
  await h.stop();
});

test('a copy has the whole value, or the text in the list when that fails', async t => {
  const { h, action, until, context } = await setup(t);
  action('copyValue', { context, view: 'variables', expression: 'program', value: '{…}' });
  assert.deepEqual(JSON.parse((await until('copy')).text), { line: 1, next: 'add 2' });
  action('copyValue', { context, view: 'watch', expression: 'missing', value: 'shown' });
  assert.equal((await until('copy')).text, 'shown');
  action('copyValue', { context: 'old', view: 'watch', expression: 'count', value: 'old' });
  action('copyValue', { context, view: 'watch', expression: 'count', value: '?' });
  assert.equal((await until('copy')).text, '0');
  await h.stop();
});

test('an extension names the expression at the cursor for Watch', async t => {
  const { h, path, until } = await setup(t);
  h.send({ type: 'document', path, text: 'add 2\n', version: 1, active: true, dirty: false,
    languageId: 'counter', activePosition: { line: 0, character: 1 } });
  const ask = position => h.send({ type: 'language', feature: 'watchExpression', path, version: 1, position });
  ask({ line: 0, character: 1 });
  assert.equal((await until('addWatch')).expression, 'count');
  ask({ line: 1, character: 0 });
  assert.match((await h.next('message')).text, /Place the cursor on a name/);
  await h.stop();
});

test('odd answers of a debugger do no harm', async () => {
  assert.deepEqual(describe({ value: null, type: 7, evaluateName: '' }),
    { value: '', reference: 0, type: undefined, evaluateName: undefined, lazy: undefined, memory: undefined });
  assert.equal(describe({ value: '1', memoryReference: '' }).memory, undefined);
  assert.equal(describe({ value: '1', memoryReference: '0x10' }).memory, '0x10');
  const lazy = { name: 'size', value: '…', type: 'number', variablesReference: 4, presentationHint: { lazy: true } };
  const answer = (...variables) => async () => ({ variables });
  assert.equal(await resolveLazy(answer(), lazy), lazy);
  assert.equal(await resolveLazy(answer({}, {}), lazy), lazy);
  const real = await resolveLazy(answer({ name: '', value: '3', variablesReference: 0 }), lazy);
  assert.deepEqual(describe(real), { value: '3', reference: 0, type: 'number', evaluateName: undefined, lazy: undefined, memory: undefined });
  assert.equal(real.name, 'size');
});
