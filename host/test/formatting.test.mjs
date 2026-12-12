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
  const format = selectionOnly => h.send({ type: 'format', path: doc.path, selectionOnly });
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
  assert.deepEqual(event.selection, {
    before: [pos(0, 17), pos(0, 9)], after: [pos(0, 19), pos(0, 9)],
  });
  assert.deepEqual(await command('test.formattingCalls'), [['ranges', [0, 9, 0, 17], 4, true]]);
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
