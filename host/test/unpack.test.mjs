import assert from 'node:assert/strict';
import { test } from 'node:test';
import { files } from '../unpack.mjs';

function entry(name, data = '', { kind = '0', mode = '644', link = '' } = {}) {
  const head = Buffer.alloc(512), body = Buffer.from(data);
  head.write(name, 0);
  head.write(mode.padStart(7, '0'), 100);
  head.write(body.length.toString(8).padStart(11, '0'), 124);
  head.write(kind, 156);
  head.write(link, 157);
  return Buffer.concat([head, body, Buffer.alloc((512 - body.length % 512) % 512)]);
}

function described(name) {
  const text = ` path=${name}\n`, size = Buffer.byteLength(text);
  return entry('pax_header', size + String(size).length + text, { kind: 'x' });
}

test('an archive gives its files with long names, other letters and modes', () => {
  const long = 'top/' + 'folder/'.repeat(20) + 'file.txt';
  const bytes = Buffer.concat([
    entry('pax_global_header', '52 comment=1234567890123456789012345678901234567890\n', { kind: 'g' }),
    entry('top/', '', { kind: '5' }), entry('top/run.sh', 'echo', { mode: '775' }),
    described('top/üm laut汉语/汉语.txt'), entry('top/short', 'text'.repeat(200)),
    described(long), entry(long.slice(0, 99), ''),
    entry('top/link', '', { kind: '2', link: 'run.sh' }), entry('top/last', 'end'), Buffer.alloc(1024),
  ]);
  const found = [...files(bytes)].map(({ name, data, mode }) => [name, data.length, mode.toString(8)]);
  assert.deepEqual(found, [['top/run.sh', 4, '775'], ['top/üm laut汉语/汉语.txt', 800, '644'], [long, 0, '644'], ['top/last', 3, '644']]);
});

test('a damaged archive is refused', () => {
  const bytes = entry('top/file', 'text');
  bytes.write('nothing', 124);
  assert.throws(() => [...files(bytes)], /damaged/);
});
