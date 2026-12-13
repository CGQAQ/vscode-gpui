import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/editor-layout-fixture');
const get = 'vscode.getEditorLayout';
const set = 'vscode.setEditorLayout';
const alias = 'layoutEditorGroups';
const presets = [
  'Single', 'TwoColumns', 'ThreeColumns', 'TwoRows', 'ThreeRows', 'TwoByTwoGrid', 'TwoColumnsBottom', 'TwoRowsRight',
].map(name => 'workbench.action.editorLayout' + name);
const sizing = [
  'toggleMaximizeEditorGroup', 'maximizeEditorHideSidebar', 'minimizeOtherEditors', 'minimizeOtherEditorsHideSidebar',
  'toggleEditorWidths', 'evenEditorWidths', 'increaseViewSize', 'decreaseViewSize',
  'increaseViewWidth', 'increaseViewHeight', 'decreaseViewWidth', 'decreaseViewHeight',
  'positionPanelLeft', 'positionPanelRight', 'positionPanelTop', 'positionPanelBottom',
].map(name => 'workbench.action.' + name);
const navigation = [
  'focusFirstEditorGroup', 'focusSecondEditorGroup', 'focusThirdEditorGroup', 'focusFourthEditorGroup',
  'focusFifthEditorGroup', 'focusSixthEditorGroup', 'focusSeventhEditorGroup', 'focusEighthEditorGroup',
  'focusLastEditorGroup', 'focusNextGroup', 'focusPreviousGroup',
  'focusLeftGroup', 'focusRightGroup', 'focusAboveGroup', 'focusBelowGroup',
  'focusLeftGroupWithoutWrap', 'focusRightGroupWithoutWrap', 'focusAboveGroupWithoutWrap', 'focusBelowGroupWithoutWrap',
  'moveActiveEditorGroupLeft', 'moveActiveEditorGroupRight', 'moveActiveEditorGroupUp', 'moveActiveEditorGroupDown',
].map(name => 'workbench.action.' + name);
const movement = [
  'newGroupLeft', 'newGroupRight', 'newGroupAbove', 'newGroupBelow',
  'moveEditorToLeftGroup', 'moveEditorToRightGroup', 'moveEditorToAboveGroup', 'moveEditorToBelowGroup',
  'moveEditorToPreviousGroup', 'moveEditorToNextGroup', 'moveEditorToFirstGroup', 'moveEditorToLastGroup',
  'moveEditorLeftInGroup', 'moveEditorRightInGroup', 'moveEditorToStart', 'moveEditorToEnd',
].map(name => 'workbench.action.' + name);
const splits = [
  'splitEditor', 'splitEditorLeft', 'splitEditorRight', 'splitEditorUp', 'splitEditorDown', 'splitEditorOrthogonal',
].map(name => 'workbench.action.' + name);
const duplicates = ['Left', 'Right', 'Up', 'Down'].map(direction => 'workbench.action.duplicateActiveEditorGroup' + direction);

function invoke(h, ...args) {
  h.send({ type: 'command', id: 'test.layout', args });
}

async function request(h, id, argument) {
  const { requestId, ...payload } = await h.next('layoutCommand');
  assert.ok(Number.isSafeInteger(requestId));
  const expected = { type: 'layoutCommand', id };
  if (id === 'moveActiveEditor' || id === 'copyActiveEditor') expected.args = argument;
  else if (argument) expected.layout = argument;
  assert.deepEqual(payload, expected);
  return { requestId };
}

async function inspect(h, layout, groups) {
  h.result(await request(h, get), layout);
  assert.deepEqual(await h.message(), { layout, groups });
}

test('extensions discover and run the standard layout presets without forwarding command arguments', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('test.layoutCommands');
  assert.deepEqual(await h.message(), [get, set, alias, ...presets].sort());
  const initial = { orientation: 0, groups: [{ size: 1000 }] };
  invoke(h);
  await inspect(h, initial, [[]]);
  for (const id of presets) {
    invoke(h, id, { groups: [{}] });
    h.result(await request(h, id), 'ignored');
    await inspect(h, initial, [[]]);
  }
  await h.stop();
});

test('extensions can discover and await group sizing and view resize commands', async t => {
  const h = await launch(t, project(t), fixture);
  h.send({ type: 'command', id: 'test.layoutCommands', args: [sizing] });
  assert.deepEqual(await h.message(), [...sizing].sort());
  const tabs = ['A', 'B'].map(id => ({ id, title: id, kind: 'text' }));
  h.send({ type: 'tabs', tabs, active: 0, groups: [
    { id: 1, indices: [0], active: 0 }, { id: 2, indices: [1], active: 1 },
  ] });
  for (const id of sizing) {
    invoke(h, id);
    h.result(await request(h, id), null);
    await inspect(h, { orientation: 0, groups: [{ size: 600 }, { size: 400 }] }, [['A'], ['B']]);
  }
  await h.stop();
});

test('extensions discover and execute indexed, directional and move-group commands', async t => {
  const h = await launch(t, project(t), fixture);
  const requested = [...navigation, 'workbench.action.focusNinthEditorGroup', 'workbench.action.focusFirstGroup'];
  h.send({ type: 'command', id: 'test.layoutCommands', args: [requested] });
  assert.deepEqual(await h.message(), [...navigation].sort());
  for (const id of navigation) {
    invoke(h, id);
    h.result(await request(h, id), null);
    await inspect(h, { orientation: 0, groups: [{}] }, [[]]);
  }
  await h.stop();
});

test('extensions discover editor placement settings, group creation and movement commands', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('test.layoutSettings');
  assert.deepEqual(await h.message(), [true, 'right', 'right', true]);
  const requested = [...movement, 'moveActiveEditor'];
  h.send({ type: 'command', id: 'test.layoutCommands', args: [requested] });
  assert.deepEqual(await h.message(), requested.sort());
  for (const id of movement) {
    invoke(h, id, { to: 'left', value: 2 });
    h.result(await request(h, id), null);
    await inspect(h, { orientation: 0, groups: [{}] }, [[]]);
  }
  await h.stop();
});

test('all six split commands are discoverable, await the layout change and propagate failures', async t => {
  const h = await launch(t, project(t), fixture);
  h.send({ type: 'command', id: 'test.layoutCommands', args: [splits] });
  assert.deepEqual(await h.message(), [...splits].sort());
  for (const id of splits) {
    invoke(h, id, { ignored: true });
    h.result(await request(h, id), 'ignored');
    await inspect(h, { orientation: 0, groups: [{}] }, [[]]);
  }
  invoke(h, splits[0]);
  h.result(await request(h, splits[0]), 'Cannot split this editor', false);
  assert.deepEqual(await h.message(), { error: 'Cannot split this editor' });
  await h.stop();
});

test('splitting accepts snapshots before tabs and preserves editor identity through a sibling edit and close', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const probe = (...args) => h.send({ type: 'command', id: 'test.layoutSplit', args });
  const file = id => ({ id, title: 'test.js', path: p.path, kind: 'text' });
  const [first, second] = [file('text:1'), file('text:2')];
  const layout = (...tabs) => h.send({
    type: 'tabs', tabs, active: tabs.length - 1,
    groups: tabs.map((_, i) => ({ id: i + 1, active: i, indices: [i] })),
  });
  const pos = character => ({ line: 0, character });
  const snapshot = (tab, at, version = 1, text = 'source') => h.send({
    type: 'document', path: p.path, tabId: tab.id, active: version === 1 || tab === second,
    text, version, dirty: version > 1, languageId: 'javascript', anchor: pos(at), activePosition: pos(at),
  });
  snapshot(first, 1);
  layout(first);
  probe();
  const initial = await h.message();
  const left = initial.views[0];
  probe('workbench.action.splitEditorRight');
  const split = await request(h, 'workbench.action.splitEditorRight');
  snapshot(second, 4);
  layout(first, second);
  h.result(split);
  const opened = await h.message();
  const right = opened.views[1];
  assert.notEqual(left.editor, right.editor);
  assert.deepEqual(opened, {
    focused: 2, active: 2, shared: true, documents: 1, ok: true,
    views: [left, { ...left, column: 2, editor: right.editor, anchor: [0, 4], cursor: [0, 4] }],
  });
  probe('select', 1, 0, 3, 0, 1);
  const selection = await h.next('selection');
  assert.equal(selection.tabId, first.id);
  h.send(selection);
  assert.deepEqual(await h.next('revealRange'), {
    type: 'revealRange', path: p.path, tabId: first.id, kind: 0, start: pos(1), end: pos(3),
  });
  assert.deepEqual((await h.message()).views, [{ ...left, anchor: [0, 3] }, right]);
  probe('edit', 1, 'X');
  const edit = await h.next('edit');
  assert.equal(edit.tabId, first.id);
  assert.equal(edit.text, 'sXrce');
  snapshot(first, 2, 2, edit.text);
  snapshot(second, 3, 2, edit.text);
  h.result(edit);
  const changed = await h.message();
  assert.equal(changed.ok, true);
  assert.deepEqual(changed.views.map(v => [v.text, v.version, v.dirty]), [[edit.text, 2, true], [edit.text, 2, true]]);
  probe('save', 2);
  const save = await h.next('saveRequest');
  h.send({ type: 'save', path: p.path });
  h.result(save);
  const saved = await h.message();
  assert.deepEqual(saved.views.map(v => v.dirty), [false, false]);
  probe('close', 1);
  const close = await h.next('closeTabs');
  assert.deepEqual(close.ids, [first.id]);
  assert.equal(close.preserveFocus, true);
  layout(second);
  h.result(close);
  assert.deepEqual(await h.message(), { ...saved, focused: 1, active: 1, views: [{ ...saved.views[1], column: 1 }] });
  await h.stop();
});

test('explicit group closes include populated and empty panes when automatic group removal is disabled', async t => {
  const p = project(t);
  mkdirSync(resolve(p.root, '.vscode'));
  writeFileSync(resolve(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'workbench.editor.closeEmptyGroups': false,
    'workbench.editor.focusRecentEditorAfterClose': false,
  }));
  const h = await launch(t, p, fixture);
  h.command('test.layoutSettings');
  assert.deepEqual(await h.message(), [false, 'right', 'right', false]);
  const tabs = [
    { id: 'file', title: 'test.js', path: p.path, kind: 'text' },
    { id: 'B', title: 'B', kind: 'text' }, { id: 'C', title: 'C', kind: 'text' },
  ];
  const first = { id: 1, indices: [0], active: 0 };
  h.send({ type: 'document', path: p.path, active: true, text: 'source', languageId: 'javascript', version: 1 });
  h.send({ type: 'tabs', tabs, active: 0, groups: [
    first, { id: 2, indices: [], active: -1 }, { id: 3, indices: [1, 2], active: 1 },
  ] });
  const close = (...args) => h.send({ type: 'command', id: 'test.layoutCloseGroup', args });
  close(3);
  const cancelled = await h.next('closeTabs');
  assert.deepEqual(cancelled.closeGroups, [2]);
  assert.deepEqual(cancelled.ids, ['B', 'C']);
  assert.equal(cancelled.preserveFocus, false);
  h.result(cancelled, null, false);
  assert.deepEqual(await h.message(), { focused: 1, editor: p.path, groups: [['test.js'], [], ['B', 'C']], closed: false });
  close(3, 2, 3);
  const combined = await h.next('closeTabs');
  assert.deepEqual(combined.closeGroups, [1, 2]);
  assert.deepEqual(combined.ids, ['B', 'C']);
  h.send({ type: 'tabs', tabs: [tabs[0]], active: 0, groups: [first] });
  h.result(combined);
  assert.deepEqual(await h.message(), { focused: 1, editor: p.path, groups: [['test.js']], closed: true });
  await h.stop();
});

test('moveActiveEditor forwards only its command fields and waits for the new active group', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const id = 'moveActiveEditor';
  const tabs = [{ id: 'file', title: 'test.js', path: p.path, kind: 'text' }, { id: 'B', title: 'B', kind: 'text' }];
  h.send({ type: 'document', path: p.path, active: true, text: 'source', languageId: 'javascript', version: 1 });
  h.send({ type: 'tabs', tabs, active: 0, groups: [
    { id: 1, indices: [0, 1], active: 0 }, { id: 2, indices: [], active: -1 },
  ] });
  const move = { to: 'position', by: 'group', value: 2 };
  h.send({ type: 'command', id: 'test.layoutFocus', args: [id, { ...move, unrelated: true }, 'ignored'] });
  const change = await request(h, id, move);
  h.send({ type: 'tabs', tabs, active: 0, groups: [
    { id: 1, indices: [1], active: 1 }, { id: 2, indices: [0], active: 0 },
  ] });
  h.result(change, null);
  assert.deepEqual(await h.message(), { focused: 2, editor: p.path, groups: [['B'], ['test.js']] });
  await h.stop();
});

test('extensions discover copy and duplicate commands and observe the copied editor before resolution', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const id = 'copyActiveEditor';
  const requested = [id, ...duplicates];
  h.send({ type: 'command', id: 'test.layoutCommands', args: [requested] });
  assert.deepEqual(await h.message(), requested.sort());
  const source = { id: 'file', title: 'test.js', path: p.path, kind: 'text' };
  const first = { id: 1, indices: [0], active: 0 };
  const second = { id: 2, indices: [1], active: 1 };
  h.send({ type: 'document', path: p.path, tabId: source.id, active: true, text: 'source', languageId: 'javascript', version: 1 });
  h.send({ type: 'tabs', tabs: [source], active: 0, groups: [first] });
  const args = { to: 'position', by: 'group', value: 2 };
  h.send({ type: 'command', id: 'test.layoutFocus', args: [id, { ...args, unrelated: true }, 'ignored'] });
  const copy = await request(h, id, args);
  const tabs = [source, { ...source, id: 'copy' }];
  h.send({ type: 'tabs', tabs, active: 1, groups: [first, second] });
  h.result(copy);
  assert.deepEqual(await h.message(), { focused: 2, editor: p.path, groups: [['test.js'], ['test.js']] });
  for (const command of duplicates) {
    h.send({ type: 'command', id: 'test.layoutFocus', args: [command, { ignored: true }] });
    const change = await request(h, command);
    const before = command.endsWith('Left') || command.endsWith('Up');
    const groups = (before ? [0, 2, 1] : [0, 1, 2]).map((active, i) => ({ id: i + 1, indices: [active], active }));
    h.send({ type: 'tabs', tabs: [...tabs, { ...source, id: command }], active: 2, groups });
    h.result(change);
    assert.deepEqual(await h.message(), { focused: before ? 2 : 3, editor: p.path, groups: [['test.js'], ['test.js'], ['test.js']] });
    h.send({ type: 'tabs', tabs, active: 1, groups: [first, second] });
  }
  invoke(h, duplicates[0]);
  h.result(await request(h, duplicates[0]), 'Cannot duplicate this group', false);
  assert.deepEqual(await h.message(), { error: 'Cannot duplicate this group' });
  await h.stop();
});

for (const id of ['moveActiveEditor', 'copyActiveEditor']) {
  test(`${id} supports omitted arguments, checks target and unit, and bounds signed offsets`, async t => {
    const h = await launch(t, project(t), fixture);
    // User and extension keybindings dispatch a native command with one argument.
    const binding = { by: 'group', to: 'right' };
    h.send({ type: 'command', id, args: [binding], resource: null });
    h.result(await request(h, id, binding));
    for (const argument of [null, 1, [], {}, { to: 'unknown' }, { to: 'up', by: 'column' },
      ...['1', null, 1.5, -(2 ** 31) - 1, 2 ** 31].map(value => ({ to: 'left', value }))]) {
      invoke(h, id, argument);
      assert.match((await h.message()).error, new RegExp(id));
    }
    for (const argument of [undefined, { to: 'center' }, { to: 'previous', by: 'group' },
      ...[0, -(2 ** 31), 2 ** 31 - 1].map(value => ({ to: 'right', by: 'tab', value }))]) {
      if (argument === undefined) invoke(h, id);
      else invoke(h, id, argument);
      h.result(await request(h, id, argument ?? {}), 'Command refused', false);
      assert.deepEqual(await h.message(), { error: 'Command refused' });
    }
    await h.stop();
  });
}

test('an empty group can gain focus without taking the visible file as its active tab or text editor', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const file = { id: 1, indices: [0], active: 0 };
  const empty = { id: 2, indices: [], active: -1 };
  const tabs = [{ id: 'source', kind: 'text', title: 'test.js', path: p.path }];
  const focus = (...args) => h.send({ type: 'command', id: 'test.layoutFocus', args });
  h.send({ type: 'document', path: p.path, active: true, text: 'source', languageId: 'javascript', version: 1 });
  h.send({ type: 'tabs', tabs, active: 0, groups: [file] });
  focus();
  assert.deepEqual(await h.message(), { focused: 1, editor: p.path, groups: [['test.js']] });

  const id = 'workbench.action.focusSecondEditorGroup';
  focus(id);
  const split = await request(h, id);
  const snapshot = { type: 'tabs', tabs, active: -1, focused: 1, groups: [file, empty] };
  h.send(snapshot);
  h.send({ type: 'blur' });
  h.result(split, null);
  const groups = [['test.js'], []];
  assert.deepEqual(await h.message(), { focused: 2, editor: null, groups });

  // Moving focus between existing groups follows the incremental tab update path.
  h.send({ ...snapshot, active: 0, focused: 0 });
  focus();
  assert.deepEqual(await h.message(), { focused: 1, editor: p.path, groups });
  h.send(snapshot);
  focus();
  assert.deepEqual(await h.message(), { focused: 2, editor: null, groups });
  h.send({ type: 'tabs', tabs: [], active: -1, groups: [{ ...empty, id: 1 }, empty] });
  focus();
  assert.deepEqual(await h.message(), { focused: 1, editor: null, groups: [[], []] });
  await h.stop();
});

test('opening a background model preserves empty group focus until the extension explicitly shows it', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture, resolve('test/fixture'));
  const left = { id: 'left', kind: 'text', title: 'left.js', path: resolve(p.root, 'left.js') };
  const right = { id: 'right', kind: 'text', title: 'test.js', path: p.path };
  const visible = { id: 1, indices: [0], active: 0 };
  const snapshot = { type: 'tabs', active: -1, focused: 1, tabs: [left], groups: [visible, { id: 2, indices: [], active: -1 }] };
  const document = { type: 'document', languageId: 'javascript', active: false, version: 1, dirty: false };
  h.send(snapshot);
  h.send({ ...document, path: left.path, text: 'left' });
  // test.open calls openTextDocument(test.js), then showTextDocument(document).
  h.command('test.open');
  const preload = await h.next('open');
  assert.equal(preload.path, p.path);
  assert.equal(preload.background, true);
  h.send({ ...document, path: p.path, text: 'source' });
  h.result(preload);
  const show = await h.next('open');
  assert.equal(show.path, p.path);
  assert.equal(show.background, undefined);
  h.command('test.layoutFocus');
  assert.deepEqual(await h.message(), { focused: 2, editor: null, groups: [['left.js'], []] });
  h.send({ ...snapshot, active: 1, tabs: [left, right], groups: [visible, { id: 2, indices: [1], active: 1 }] });
  h.result(show);
  assert.equal(await h.message(), 'source');
  h.command('test.layoutFocus');
  assert.deepEqual(await h.message(), { focused: 2, editor: p.path, groups: [['left.js'], ['test.js']] });
  await h.stop();
});

test('setEditorLayout awaits the native tab snapshot and getEditorLayout returns the complete split tree', async t => {
  const h = await launch(t, project(t), fixture);
  const layout = { orientation: 1, groups: [{ size: 0.3 }, { size: 0.7, groups: [{}, {}] }] };
  invoke(h, set, layout, { ignored: true });
  const change = await request(h, set, layout);
  const tabs = ['A', 'B'].map(id => ({ id, title: id, kind: 'text' }));
  h.send({ type: 'tabs', tabs, active: 1, groups: [
    { id: 1, indices: [0], active: 0 }, { id: 2, indices: [], active: -1 }, { id: 3, indices: [1], active: 1 },
  ] });
  h.result(change, true);
  const groups = [['A'], [], ['B']];
  const actual = { orientation: 1, groups: [{ size: 300 }, { size: 700, groups: [{ size: 550 }, { size: 450 }] }] };
  await inspect(h, actual, groups);
  invoke(h, get, layout);
  await inspect(h, actual, groups);
  invoke(h, set, actual);
  h.result(await request(h, set, actual), null);
  await inspect(h, actual, groups);
  await h.stop();
});

test('the layout alias accepts an implicit orientation and strips unrecognized group properties', async t => {
  const h = await launch(t, project(t), fixture);
  invoke(h, alias, { ignored: 3, groups: [{ size: 0, id: 'ignored' }, { groups: [{ data: 'ignored' }, {}] }] });
  const expected = { groups: [{ size: 0 }, { groups: [{}, {}] }] };
  h.result(await request(h, alias, expected), null);
  await inspect(h, { orientation: 0, ...expected }, [[]]);
  await h.stop();
});

test('malformed layouts are rejected before dispatch and group limits count all nested leaves', async t => {
  const h = await launch(t, project(t), fixture);
  const row = n => ({ groups: Array.from({ length: n }, () => ({})) });
  const tree = depth => depth ? { groups: [{}, tree(depth - 1)] } : {};
  invoke(h, set);
  assert.match((await h.message()).error, /editor layout/i);
  for (const layout of [
    null, 'horizontal', [], {}, { groups: null }, { groups: {} }, row(0),
    { orientation: 2, groups: [{}] }, { orientation: '0', groups: [{}] },
    ...[null, [], 1, { size: null }, { size: -1 }, { size: '2' }, { orientation: 1 }, { groups: [] }]
      .map(group => ({ groups: [{}, group] })),
    row(65), { groups: [row(32), row(33)] }, tree(17),
  ]) {
    invoke(h, set, layout);
    assert.match((await h.message()).error, /editor layout/i);
  }
  invoke(h, alias, { groups: [null] });
  assert.match((await h.message()).error, /editor layout/i);
  for (const layout of [row(64), tree(16)]) {
    invoke(h, set, layout);
    h.result(await request(h, set, layout), null);
    await inspect(h, layout, [[]]);
  }
  await h.stop();
});

test('native layout failures reject the extension command for presets, sizing, reads and writes', async t => {
  const h = await launch(t, project(t), fixture);
  for (const id of [get, set, alias, presets[0], sizing[0], sizing.at(-1)]) {
    const layout = id === set || id === alias ? { groups: [{}] } : undefined;
    invoke(h, id, layout);
    h.result(await request(h, id, layout), 'Layout unavailable', false);
    assert.deepEqual(await h.message(), { error: 'Layout unavailable' });
  }
  await h.stop();
});
