import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { project, launch } from './helpers.mjs';

const fixture = resolve('test/conditions-fixture');
const document = p => ({
  type: 'document', path: p.path, version: 1, languageId: 'javascript', text: 'example', dirty: false, active: true,
  anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 0 },
});
const editor = 0xf000f, all = 0xffffffff;

/** The first menus for which `ready` holds. */
async function menus(h, ready) {
  for (;;) {
    const event = await h.next('menus');
    if (ready(event)) return event;
  }
}

test('shortcuts of extensions leave to the window what only the window knows', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  await h.next('menus');
  h.send(document(p));
  const { bindings } = await menus(h, event => event.path === p.path);
  const [enter, down, up, held, ...others] = bindings.map(({ enabled, open }) => ({ enabled, open }));
  assert.deepEqual(enter, { enabled: 0, open: [[editor, { not: 'suggestWidgetVisible' }]] });
  assert.deepEqual(down, { enabled: 0, open: undefined });
  assert.deepEqual(up, { enabled: 0xf000f00, open: [[(all & ~0xf000f00) >>> 0,
    { any: [{ is: 'listFocus' }, { like: ['focusedView', '^scm\\.', 'i'] }] }]] });
  // The condition of the command counts as well, and its context isn't there yet.
  assert.equal(held.enabled, 0);
  assert.deepEqual(held.open, [[editor, { all: [{ is: 'conditions.mode' }, { not: 'inlineSuggestionVisible' }] }]]);
  assert.deepEqual(others.at(-1), { enabled: 0, open: [[all, { is: 'sideBarFocus' }]] });
  h.send({ type: 'command', id: 'conditions.mode', args: ['insert'] });
  const next = await menus(h, event => !event.bindings[3].open?.[0][1].all);
  assert.deepEqual(next.bindings[3].open, [[editor, { not: 'inlineSuggestionVisible' }]]);
  await h.stop();
});

test('a minus takes shortcuts away as in VS Code', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const { bindings } = await h.next('menus');
  const kept = bindings.filter(({ id }) => id === 'conditions.gone');
  // The first one has a narrower condition than the minus. The second one has
  // a wider one and stays. The third one begins with the key.
  const removals = kept.filter(({ removes }) => removes);
  assert.deepEqual(kept.filter(({ removes }) => !removes).map(({ key }) => key), ['ctrl-alt-b']);
  assert.equal(removals.length, 3);
  const save = bindings.find(({ id }) => id === 'workbench.action.files.save');
  assert.equal(save.removes, true);
  assert.equal(save.key, 'ctrl-s');
  await h.stop();
});

test('menus get the answers of the window', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const { names } = await h.next('conditionNames');
  for (const name of ['groupEditorsCount', 'inlineSuggestionVisible', 'panelPosition', 'parameterHintsVisible']) {
    assert.ok(names.includes(name), name);
  }
  // Those of shortcuts are not needed, and others are known.
  for (const name of ['suggestWidgetVisible', 'editorTextFocus', 'config.conditions.on']) assert.ok(!names.includes(name), name);
  h.send(document(p));
  assert.deepEqual((await menus(h, event => event.path === p.path)).editor.map(item => item.id), []);
  h.send({ type: 'command', id: 'conditions.mode', args: ['insert'] });
  assert.equal(await h.message(), 'mode insert');
  h.send({ type: 'conditions', values: { groupEditorsCount: '2', panelPosition: 'left', parameterHintsVisible: 'true', inlineSuggestionVisible: 'false' } });
  const shown = await menus(h, event => event.editor.length === 2);
  assert.deepEqual(shown.editor.map(item => [item.id, item.enabled]), [['conditions.held', all], ['conditions.plain', all]]);
  h.send({ type: 'conditions', values: { groupEditorsCount: '2', inlineSuggestionVisible: 'true' } });
  const { editor: [only], palette } = await menus(h, event => event.editor.length === 1);
  assert.deepEqual([only.id, only.enabled, palette['conditions.held']], ['conditions.held', 0, 0]);
  await h.stop();
});

test('shortcuts of the user can ask for settings and for what extensions set', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  await h.next('menus');
  const vim = "conditions.mode == 'insert' && !suggestWidgetVisible && resourceFilename =~ /^test/";
  h.send({ type: 'userConditions', rules: [vim, 'config.conditions.on', 'editorTextFocus &&'] });
  const before = await menus(h, event => event.rules);
  // A broken condition gets no answer, and the context isn't there yet.
  assert.deepEqual(Object.keys(before.rules), [vim, 'config.conditions.on']);
  assert.deepEqual(before.rules['config.conditions.on'], { enabled: all });
  assert.equal(before.rules[vim].enabled, 0);
  assert.equal(before.rules[vim].open, undefined);
  h.send({ type: 'command', id: 'conditions.mode', args: ['insert'] });
  h.send(document(p));
  const after = await menus(h, event => event.rules[vim].open?.[0][1].not);
  assert.deepEqual(after.rules[vim], { enabled: 0, open: [[all, { not: 'suggestWidgetVisible' }]] });
  await h.stop();
});

test('a button has a second command for Alt', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  await h.next('menus');
  h.send(document(p));
  const { title } = await menus(h, event => event.path === p.path);
  const [first, second, third] = title.map(item => item.alt);
  assert.deepEqual([first.id, first.title, first.enabled, first.iconId], ['conditions.mode', 'Set the Mode', all, 'gear']);
  assert.deepEqual([second.id, second.enabled], ['conditions.held', 0]);
  assert.equal(third, undefined);
  h.send({ type: 'editorTitleCommand', command: 'conditions.mode', groupId: 1, resource: p.path, mask: 1 });
  assert.match(await h.message(), /^mode /);
  await h.stop();
});
