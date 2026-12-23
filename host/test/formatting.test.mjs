import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const sample = 'let x=1; let y=2;\n';

async function setup(t, text = sample, anchor = pos(0, 17), activePosition = pos(0, 9)) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/formatting-fixture'));
  const doc = {
    type: 'document', path: resolve(p.root, 'formatting.js'), version: 1, languageId: 'javascript',
    explicitLanguage: true, text, active: true, dirty: true, anchor, activePosition,
  };
  h.send(doc);
  const format = part => h.send({ type: 'format', path: doc.path, part });
  async function edit(expected) {
    const event = await h.next('edit');
    assert.equal(event.path, doc.path);
    assert.equal(event.version, doc.version);
    assert.equal(event.text, expected);
    h.result(event);
    return event;
  }
  const command = (id, ...args) => {
    h.send({ type: 'command', id, args });
    return h.message();
  };
  return { h, doc, edit, format, command };
}

test('Format Selection normalizes a reversed selection and sends one versioned edit', async t => {
  const { h, edit, format, command } = await setup(t);
  format(true);
  const event = await edit('let x=1; let y = 2;\n');
  // The editor moves its cursors itself, and keeps the row of the caret.
  assert.deepEqual(event.selection, { before: [pos(0, 17), pos(0, 9)] });
  assert.deepEqual(event.spans, [{ start: 14, end: 14, length: 1 }, { start: 15, end: 15, length: 1 }]);
  assert.equal(event.format, 'reveal');
  assert.deepEqual(await command('test.formattingCalls'), [['ranges', [0, 9, 0, 17], 4, true]]);
  await h.stop();
});

test('pasted text is formatted alone, without a question and only if nothing changed since', async t => {
  const { h, doc, edit, command } = await setup(t);
  const paste = { type: 'formatPasted', path: doc.path, version: 1, range: { start: pos(0, 0), end: pos(0, 8) } };
  h.send({ ...paste, version: 0 });
  h.send(paste);
  const event = await edit('let x = 1; let y=2;\n');
  assert.deepEqual(event.selection, { before: [pos(0, 17), pos(0, 9)] });
  assert.deepEqual(event.spans, [{ start: 5, end: 5, length: 1 }, { start: 6, end: 6, length: 1 }]);
  assert.deepEqual(await command('test.formattingCalls'), [['ranges', [0, 0, 0, 8], 4, true]]);
  await h.stop();
});

test('extension command expands an empty selection to its current line excluding CRLF', async t => {
  const line = '/* 🐈 */ let y=2;';
  const caret = pos(1, 5);
  const { h, edit, command } = await setup(t, 'let x=1;\r\n' + line + '\r\nlet z=3;', caret, caret);
  h.command('test.formatSelection');
  await edit('let x=1;\r\n/* 🐈 */ let y = 2;\r\nlet z=3;');
  assert.deepEqual(await command('test.formattingCalls'), [['ranges', [1, 0, 1, line.length], 4, true]]);
  await h.stop();
});

test('public formatting queries return typed edits, keep exact ranges and honor caller options', async t => {
  const { h, edit, command } = await setup(t);
  const at = [0, 9, 0, 17];
  const options = { tabSize: 2, insertSpaces: false };
  const full = '// formatted\nlet x = 1; let y = 2;\n';
  assert.deepEqual(await command('test.formattingApi', { at, options }), [[true, true, at, 'let y = 2;']]);
  assert.deepEqual(await command('test.formattingApi'), [[true, true, [0, 0, 1, 0], full]]);
  assert.deepEqual(await command('test.formattingCalls'), [
    ['range', at, 2, false], ['document', [0, 0, 1, 0], 4, true],
  ]);
  // Querying did not request a native edit. A subsequent explicit document
  // format still sees the same snapshot and chooses the document provider.
  h.command('editor.action.formatDocument');
  await edit(full);
  await h.stop();
});

test('only document formatting can fall back to the other kind of provider', async t => {
  const { h, edit, command, format } = await setup(t);
  format(false);
  await edit('// formatted\nlet x = 1; let y = 2;\n');
  assert.equal(await command('test.disposeFormatter', 'document'), 'disposed');
  format(false);
  await edit('let x = 1; let y = 2;\n');
  assert.deepEqual(await command('test.formattingApi'), [[true, true, [0, 0, 1, 0], 'let x = 1; let y = 2;\n']]);
  await h.stop();
});

test('missing range support never formats the entire document as a selection', async t => {
  const { h, edit, command, format } = await setup(t);
  await command('test.formattingApi');
  assert.equal(await command('test.disposeFormatter', 'range'), 'disposed');
  format(true);
  assert.match((await h.next('message')).text, /No selection formatter/);
  assert.equal(await command('test.formattingApi', { at: [0, 9, 0, 17] }), null);
  format(false);
  await edit('// formatted\nlet x = 1; let y = 2;\n');
  await h.stop();
});

for (const kind of ['Document', 'Selection']) {
  test(kind + ' changes invalidate pending range formatting', async t => {
    const { h, doc, format } = await setup(t, '// wait\n' + sample, pos(1, 9), pos(1, 17));
    format(true);
    assert.equal(await h.message(), 'waiting');
    h.send(kind === 'Document'
      ? { ...doc, text: doc.text + '// changed', version: 2 }
      : { type: 'selection', path: doc.path, anchor: pos(1, 0), activePosition: pos(1, 8) });
    h.command('test.resumeFormatting');
    const expected = kind + ' changed before formatting completed';
    assert.equal((await h.next('error')).text, expected);
    await h.stop(new RegExp('Error: ' + expected));
  });
}

for (const configured of [false, true]) {
  test(configured ? 'formatting respects a per-language default over a workspace default'
    : 'multiple formatters present a cancellable picker', async t => {
    const p = project(t);
    if (configured) {
      mkdirSync(resolve(p.root, '.vscode'));
      writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify({
        'editor.defaultFormatter': 'gpui.test',
        '[javascript]': { 'editor.defaultFormatter': 'gpui.formatting-test' },
      }));
    }
    const h = await launch(t, p, resolve('test/fixture'), resolve('test/formatting-fixture'));
    const path = resolve(p.root, 'formatting.js');
    h.send({ type: 'document', path, version: 1, text: sample, languageId: 'javascript', active: true });
    h.send({ type: 'format', path });
    if (!configured) {
      h.result(await h.next('pick'), undefined, false);
      h.send({ type: 'format', path });
      const picker = await h.next('pick');
      assert.equal(picker.title, 'Format Document With…');
      assert.equal(picker.items.length, 2);
      h.result(picker, picker.items.find(item => item.description === 'gpui.formatting-test').handle);
    }
    const result = await h.next('edit');
    assert.equal(result.text, '// formatted\nlet x = 1; let y = 2;\n');
    h.result(result);
    await h.stop();
  });
}

test('Format Modified Lines sends each changed block and leaves other lines alone', async t => {
  const { h, doc, edit, format, command } = await setup(t, 'let a=1;\nlet b=2;\nlet c=3;\nlet d=4;\n', pos(0, 0), pos(0, 0));
  const modified = async before => {
    format('modified');
    const request = await h.next('gitOriginal');
    assert.equal(request.path, doc.path);
    h.result(request, before, before !== undefined);
  };
  await modified('let a=0;\nlet b=2;\nlet c=3;\nlet d=0;\n');
  await edit('let a = 1;\nlet b=2;\nlet c=3;\nlet d = 4;\n');
  assert.deepEqual(await command('test.formattingCalls'), [
    ['ranges', [0, 0, 0, 8], 4, true], ['ranges', [3, 0, 3, 8], 4, true],
  ]);
  // Nothing changed, and a file that source control does not know.
  await modified(doc.text);
  assert.equal((await h.next('message')).text, 'No modified lines to format.');
  await modified();
  assert.equal((await h.next('message')).text, 'Source control has no earlier version of this file.');
  await h.stop();
});

test('modified blocks whose edits overlap are formatted once as one range', async t => {
  const { h, edit, format, command } = await setup(t, 'let a=1;\nlet b=2;\nlet c=3;\nlet d=4;\n', pos(0, 0), pos(0, 0));
  await command('test.formattingApi');
  assert.equal(await command('test.wideFormatter'), 'registered');
  format('modified');
  h.result(await h.next('gitOriginal'), 'let a=0;\nlet b=2;\nlet c=0;\nlet d=4;\n');
  // Lines one and three each reach the next line. Those results do not touch.
  await edit('let a = 1;\nlet b = 2;\nlet c = 3;\nlet d = 4;\n');
  const wide = (await command('test.formattingCalls')).filter(call => call[0] === 'wide').map(call => call[1]);
  assert.deepEqual(wide, [[0, 0, 1, 8], [2, 0, 3, 8]]);
  format('modified');
  h.result(await h.next('gitOriginal'), 'let a=0;\nlet b=2;\nlet d=4;\n');
  await edit('let a = 1;\nlet b = 2;\nlet c = 3;\nlet d = 4;\n');
  await h.stop();
});

test('Format chooses the selection or the document', async t => {
  const { h, doc, edit } = await setup(t);
  h.command('editor.action.format');
  await edit('let x=1; let y = 2;\n');
  h.send({ type: 'selection', path: doc.path, anchor: pos(0, 3), activePosition: pos(0, 3) });
  h.command('editor.action.format');
  await edit('// formatted\nlet x = 1; let y = 2;\n');
  h.command('editor.action.formatChanges');
  h.result(await h.next('gitOriginal'), 'other\n');
  await edit('let x = 1; let y = 2;\n');
  await h.stop();
});

for (const [mode, before, expected] of [
  ['modifications', 'let a=0;\nlet b=2;\n', 'let a = 1;\nlet b=2;\n'],
  ['modifications', undefined, undefined],
  ['modificationsIfAvailable', undefined, '// formatted\nlet a = 1;\nlet b = 2;\n'],
  ['modificationsIfAvailable', 'let a=1;\nlet b=2;\n', undefined],
]) {
  test('saving with ' + mode + (before === undefined ? ' and no earlier version ' : ' ')
    + (expected ? 'formats' : 'changes nothing'), async t => {
    const p = project(t);
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify({
      'editor.formatOnSave': true, 'editor.formatOnSaveMode': mode,
    }));
    const h = await launch(t, p, resolve('test/formatting-fixture'));
    const doc = {
      type: 'document', path: resolve(p.root, 'formatting.js'), version: 1, languageId: 'javascript',
      explicitLanguage: true, text: 'let a=1;\nlet b=2;\n', active: true, dirty: true,
    };
    h.send(doc);
    h.send({ type: 'prepareSave', reason: 'manual', session: 3, path: doc.path, version: 1 });
    h.result(await h.next('gitOriginal'), before, before !== undefined);
    if (expected) {
      const edit = await h.next('edit');
      assert.equal(edit.text, expected);
      assert.equal(edit.saveSession, 3);
      h.send({ ...doc, text: expected, version: 2 });
      h.result(edit);
    }
    assert.deepEqual(await h.next('preparedSave'), {
      type: 'preparedSave', path: doc.path, session: 3, version: expected ? 2 : 1,
    });
    await h.stop();
  });
}
