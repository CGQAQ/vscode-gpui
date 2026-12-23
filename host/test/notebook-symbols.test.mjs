import assert from 'node:assert/strict';
import { test } from 'node:test';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const code = (source, language) => ({ cell_type: 'code', execution_count: null, metadata: language ? { vscode: { languageId: language } } : {},
  outputs: [], source: [source] });

test('code cells tell their symbols, and again when another extension finds some', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_NOTEBOOKS: '1' };
  const path = join(p.root, 'a.ipynb');
  const cells = [code('class One:\n  def two(): 1'), { cell_type: 'markdown', metadata: {}, source: ['def no'] },
    code('def three'), code('def four', 'julia'), ...Array.from({ length: 60 }, () => code('def many'))];
  writeFileSync(path, JSON.stringify({ cells, metadata: { language_info: { name: 'python' } }, nbformat: 4, nbformat_minor: 4 }));
  const h = await launch(t, p, resolve('test/cell-symbols-fixture'));
  const until = async op => {
    for (;;) {
      const { event } = await h.next('notebook');
      if (event.op === op) return event;
    }
  };
  h.send({ type: 'notebook', op: 'open', path });
  const { id } = (await h.next('notebook')).event;
  h.send({ type: 'notebook', id, op: 'symbols' });
  const names = ({ cells }) => cells.map(({ handle, items }) => [handle, items.map(item => [item.depth, item.name])]);
  const { cells: [first], ...event } = await until('symbols');
  assert.deepEqual(first.items.map(({ name, kind, depth, start, body }) => [name, kind, depth, start, body]), [
    ['One', 4, 0, { line: 0, character: 6 }, [{ line: 0, character: 0 }, { line: 1, character: 14 }]],
    ['two', 11, 1, { line: 1, character: 6 }, [{ line: 1, character: 0 }, { line: 1, character: 14 }]],
  ]);
  assert.equal(event.id, id);

  // The text that the workbench sent last counts.
  h.send({ type: 'notebook', id, op: 'text', handle: 2, text: 'def new' });
  h.send({ type: 'notebook', id, op: 'symbols' });
  const all = names(await until('symbols'));
  assert.equal(all.length, 50);
  assert.deepEqual(all.slice(1, 4), [[2, [[0, 'new']]], [3, []], [4, [[0, 'many']]]]);

  h.command('test.moreSymbols');
  assert.deepEqual(names(await until('symbols'))[1], [2, [[0, 'new'], [0, 'new']]]);
  await h.stop();
});
