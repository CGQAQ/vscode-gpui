import assert from 'node:assert/strict';
import { test } from 'node:test';
import { writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { launch, project } from './helpers.mjs';

test('a search reads the cells of notebooks that nobody has opened', async t => {
  const p = project(t), viewType = 'gpui.text-notebook';
  const path = join(p.root, 'one.gpnb'), broken = join(p.root, 'broken.gpnb'), gone = join(p.root, 'gone.gpnb');
  const mime = 'application/vnd.code.notebook.', error = { name: 'TypeError', message: 'No', stack: '\u001b[31mTypeError\u001b[0m: No\r\n  at one' };
  const item = (mime, text) => ({ mime, base64: Buffer.from(text).toString('base64') });
  writeFileSync(path, JSON.stringify({ metadata: {}, cells: [
    { language: 'markdown', text: '# One\r\n*two*' },
    { language: 'plaintext', text: 'run()', outputs: [
      [item(mime + 'stdout', 'first ')], [item(mime + 'stdout', 'line')],
      [item('text/html', '<b>x</b>'), item('text/plain', 'plain')],
      [{ mime: 'image/png', base64: 'AAH/' }],
      [item(mime + 'error', JSON.stringify(error))],
    ] },
  ] }));
  writeFileSync(broken, 'no notebook');
  const h = await launch(t, p, resolve('../examples/notebook-extension'));
  h.send({ type: 'readNotebooks', id: 7, files: [broken, gone, path].map(path => ({ path, viewType })) });
  assert.deepEqual(await h.next('cellsThere'), { type: 'cellsThere', id: 7, path, cells: [
    { markup: true, text: '# One\n*two*', outputs: [] },
    { markup: false, text: 'run()', outputs: ['first line', 'plain', '', 'TypeError: No\n  at one'] },
  ] });
  assert.deepEqual(await h.next('searchedThere'), { type: 'searchedThere', id: 7 });
});
