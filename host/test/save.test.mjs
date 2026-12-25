import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const configured = {
  'editor.formatOnSave': true,
  'editor.codeActionsOnSave': { 'source.organizeImports': 'explicit', 'source.fixAll': 'always' },
};

async function setup(t, settings = {}, text = 'original', active = true) {
  const p = project(t);
  mkdirSync(resolve(p.root, '.vscode'));
  writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p, resolve('test/save-fixture'));
  const doc = {
    type: 'document', path: p.path, version: 7, text, languageId: 'javascript', dirty: true, active,
  };
  h.send(doc);
  const save = (reason = 'manual', session = 21) => {
    h.send({ type: 'prepareSave', reason, session, path: doc.path, version: doc.version });
  };
  async function edit(expected, session = 21) {
    const edit = await h.next('edit');
    assert.equal(edit.path, doc.path);
    assert.equal(edit.saveSession, session);
    assert.equal(edit.version, doc.version);
    assert.equal(edit.text, expected);
    doc.version++;
    doc.text = expected;
    h.send(doc);
    h.result(edit);
  }
  async function prepared(session = 21) {
    assert.deepEqual(await h.next('preparedSave'), {
      type: 'preparedSave', path: doc.path, session, version: doc.version,
    });
    assert.equal(readFileSync(doc.path, 'utf8'), 'source');
  }
  function calls() {
    h.command('test.saveLog');
    return h.message();
  }
  return { h, doc, save, edit, prepared, calls };
}

for (const affinity of [{}, { 'gpui.save-test': 1 }])
test('manual save runs configured fixes, commands, formatter and waitUntil in order on a background editor ' + JSON.stringify(affinity), async t => {
  const text = '😀\r\nsource';
  const { h, doc, save, edit, prepared, calls } = await setup(t, {
    'editor.formatOnSave': false, 'extensions.experimental.affinity': affinity,
    '[javascript]': { ...configured, 'editor.tabSize': 2, 'editor.insertSpaces': false },
  }, text, false);
  save();
  await edit('fix ' + text);
  await edit('organize fix ' + text);
  await edit('formatted organize fix ' + text);
  await edit('hook formatted organize fix ' + text);
  await prepared();
  const expected = [
    ['action', 'source.fixAll', text], ['command', 'source.fixAll.test'],
    ['action', 'source.organizeImports', 'fix ' + text], ['command', 'source.organizeImports'],
    ['format', 2, false, 'organize fix ' + text],
    ['willSave', 1, 'formatted organize fix ' + text], ['second', doc.text],
  ];
  assert.deepEqual(await calls(), expected);
  h.send({ type: 'save', path: doc.path });
  assert.deepEqual(await calls(), [...expected, ['saved', doc.text]]);
  await h.stop();
});

test('afterDelay skips formatting and code actions while providing the automatic reason', async t => {
  const { h, save, edit, prepared, calls } = await setup(t, configured);
  save('afterDelay');
  await edit('hook original');
  await prepared();
  assert.deepEqual(await calls(), [['willSave', 2, 'original'], ['second', 'hook original']]);
  await h.stop();
});

for (const reason of ['focusChange', 'windowChange']) {
  test(reason + ' applies only always actions, formats and reports FocusOut', async t => {
    const { h, save, edit, prepared, calls } = await setup(t, configured);
    save(reason);
    await edit('fix original');
    await edit('formatted fix original');
    await edit('hook formatted fix original');
    await prepared();
    assert.deepEqual(await calls(), [
      ['action', 'source.fixAll', 'original'], ['command', 'source.fixAll.test'],
      ['format', 4, true, 'fix original'], ['willSave', 3, 'formatted fix original'],
      ['second', 'hook formatted fix original'],
    ]);
    await h.stop();
  });
}

test('source subsets execute once and respect never exclusions', async t => {
  const { h, save, edit, prepared, calls } = await setup(t, {
    'editor.codeActionsOnSave': { source: true, 'source.fixAll': 'never', 'source.organizeImports': 'explicit' },
  });
  save();
  await edit('organize original');
  await edit('hook organize original');
  await prepared();
  assert.deepEqual((await calls()).slice(0, 2), [
    ['action', 'source', 'original'], ['command', 'source.organizeImports'],
  ]);
  await h.stop();
});

test('save actions cannot change another file, and the save goes on without them', async t => {
  const { h, save, edit, prepared } = await setup(t, configured, 'other');
  save();
  await edit('formatted other');
  await edit('hook formatted other');
  await prepared();
  await h.stop(/Error: Cannot apply source.(fixAll|organizeImports) to the document/g);
});

test('a slow save tells which extension works, and can be skipped or refused by an extension', async t => {
  const { h, doc, save, edit, prepared } = await setup(t, configured, 'wait');
  // The first texts come before anybody has to wait.
  save();
  const waiting = async () => {
    await edit('fix ' + doc.text);
    await edit('organize ' + doc.text);
    assert.equal(await h.message(), 'waiting');
  };
  await waiting();
  const setting = encodeURIComponent('["editor.formatOnSave"]');
  assert.deepEqual(await h.next('saveProgress'), { type: 'saveProgress', path: doc.path, session: 21,
    text: `Running 'save-test' Formatter ([configure](command:workbench.action.openSettings?${setting})).` });
  h.send({ type: 'cancelSave', session: 21, path: doc.path });
  assert.equal((await h.next('preparedSave')).cancelled, true);
  h.command('test.continueSave');

  h.command('test.refuseSave');
  h.send(Object.assign(doc, { text: 'again', version: doc.version + 1 }));
  save('manual', 22);
  await edit('fix again', 22);
  await edit('organize fix again', 22);
  assert.equal((await h.next('preparedSave')).cancelled, true);
  save('afterDelay', 23);
  await edit('hook ' + doc.text, 23);
  await prepared(23);
  await h.stop();
});

for (const cancelled of [false, true]) {
  test((cancelled ? 'cancelled' : 'stale') + ' saves cannot apply pending formatter edits', async t => {
    const { h, doc, save } = await setup(t, { 'editor.formatOnSave': true }, 'wait');
    save();
    assert.equal(await h.message(), 'waiting');
    if (cancelled) h.send({ type: 'cancelSave', session: 21, path: doc.path });
    else h.send({ ...doc, text: 'newer', version: doc.version + 1 });
    h.command('test.continueSave');
    const reply = await h.next('preparedSave');
    assert.match(reply.error, cancelled ? /cancelled/ : /changed/);
    await h.stop();
  });
}

for (const reason of ['manual', 'afterDelay']) {
  test('the editor fixes the last line after formatting and before will-save listeners on a ' + reason + ' save', async t => {
    const { h, doc, save, edit, prepared, calls } = await setup(t, {
      ...configured, 'editor.codeActionsOnSave': {}, '[javascript]': { 'files.insertFinalNewline': true },
    });
    save(reason);
    const text = reason === 'manual' ? 'formatted original' : 'original';
    if (reason === 'manual') await edit(text);
    const tidy = await h.next('tidySave');
    assert.deepEqual([tidy.path, tidy.session], [doc.path, 21]);
    doc.version++;
    doc.text += '\n';
    h.send(doc);
    h.result(tidy, doc.version);
    await edit('hook ' + text + '\n');
    await prepared();
    assert.deepEqual((await calls()).at(-2), ['willSave', reason === 'manual' ? 1 : 2, text + '\n']);
    await h.stop();
  });
}

test('an edit during the last step cancels the save', async t => {
  const { h, doc, save } = await setup(t, { 'files.trimFinalNewlines': true });
  save();
  const tidy = await h.next('tidySave');
  h.send({ ...doc, text: 'newer', version: doc.version + 1 });
  h.result(tidy, undefined, false);
  assert.match((await h.next('preparedSave')).error, /changed/);
  await h.stop();
});

test('leaving the window runs only the actions marked always when Auto Save waits for a delay', async t => {
  const settings = { ...configured, 'files.autoSave': 'afterDelay', 'editor.codeActions.triggerOnFocusChange': true };
  const { h, doc, calls } = await setup(t, settings);
  h.send({ type: 'windowState', focused: true });
  h.send({ type: 'windowState', focused: false });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'fix original');
  assert.equal(edit.saveSession, undefined);
  h.send({ ...doc, text: edit.text, version: doc.version + 1 });
  h.result(edit);
  // Another open file becomes active, so the first one loses the focus again.
  const other = resolve(doc.path, '../other.js');
  h.send({ ...doc, path: other, text: 'second', version: 1 });
  const again = await h.next('edit');
  assert.deepEqual([again.path, again.text], [doc.path, 'fix fix original']);
  h.result(again, undefined, false);
  assert.match((await h.next('error')).text, /Cannot apply source.fixAll/);
  assert.equal((await calls()).some(call => call[0] === 'willSave' || call[0] === 'format'), false);
  await h.stop(/Error: Cannot apply source.fixAll to the document/);
});

test('leaving the window changes nothing without the focus setting', async t => {
  const { h, save, edit, prepared, calls } = await setup(t, { ...configured, 'files.autoSave': 'afterDelay' });
  h.send({ type: 'windowState', focused: false });
  // This save activates the extension and shows that nothing came before it.
  save('afterDelay');
  await edit('hook original');
  await prepared();
  assert.deepEqual((await calls())[0], ['willSave', 2, 'original']);
  await h.stop();
});
