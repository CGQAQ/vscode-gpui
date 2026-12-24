// Take files out of the pinned archive of Code - OSS. The tar programs of
// different systems disagree about names in other alphabets and about links.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { archive } from './code-oss.mjs';

/** The files in a tar archive. Its folders and links are left out. */
export function* files(bytes) {
  let long;
  for (let at = 0; at + 512 <= bytes.length && bytes[at];) {
    const head = bytes.subarray(at, at + 512);
    const text = (from, size) => head.toString('utf8', from, from + size).replace(/\0[^]*/, '');
    const size = parseInt(text(124, 12), 8), kind = text(156, 1) || '0';
    if (!(size >= 0)) throw new Error('The archive is damaged at byte ' + at);
    const data = bytes.subarray(at + 512, at + 512 + size);
    at += 512 + Math.ceil(size / 512) * 512;
    if (kind === 'x') {
      // This describes the next entry, whose name is too long or not ASCII.
      long = /(?:^|\n)\d+ path=([^\n]*)\n/.exec(data.toString())?.[1];
      continue;
    }
    const name = long ?? [text(345, 155), text(0, 100)].filter(Boolean).join('/');
    long = undefined;
    if (kind === '0') yield { name, data, mode: parseInt(text(100, 8), 8) & 0o777 };
  }
}

const entries = () => files(gunzipSync(readFileSync(join(import.meta.dirname, archive))));

/** The text of one file. */
export function read(wanted) {
  for (const { name, data } of entries()) if (name === wanted) return data.toString();
  throw new Error('The archive has no ' + wanted);
}

/** Write what a pattern matches, or these files and everything in these folders. */
export function unpack(wanted, to = join(import.meta.dirname, '.cache')) {
  const missing = new Set(Array.isArray(wanted) ? wanted : []);
  for (const { name, data, mode } of entries()) {
    if (Array.isArray(wanted)) {
      const found = wanted.filter(from => name === from || name.startsWith(from + '/'));
      if (!found.length) continue;
      for (const from of found) missing.delete(from);
    } else if (!wanted.test(name)) continue;
    const path = join(to, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, data, { mode });
  }
  if (missing.size) throw new Error('The archive has no ' + [...missing].join(', '));
}
