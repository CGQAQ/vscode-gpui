import { randomUUID } from 'node:crypto';
import { constants } from 'node:fs';
import { lstat, open } from 'node:fs/promises';
import { basename, isAbsolute, relative, sep } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { UriList } from 'vs/base/common/dataTransfer.js';
import { getMediaOrTextMime } from 'vs/base/common/mime.js';
import { URI } from 'vs/base/common/uri.js';
import { containingFolder } from './workspace.mjs';

const maxBytes = 16 * 1024 * 1024;

// Paths come from a drop or an approved native paste. An extension can
// resolve bytes only for a file in this gesture, never by sending a path.
// `part` is the place of a symbol that was dragged out of Outline.
export async function transferFiles(paths, folders, part) {
  if (!Array.isArray(paths) || !paths.length || paths.length > 64 ||
      paths.some(path => typeof path !== 'string' || !isAbsolute(path))) return;
  paths = [...new Set(paths)];
  const entries = await Promise.all(paths.map(async path => ({
    path, uri: URI.file(path), stat: await lstat(path), folder: containingFolder(folders, path),
  })));
  const uriListData = entries.map(e => part ? e.uri.with({ fragment: part }) : e.uri);
  const items = [['text/uri-list', { id: randomUUID(), uriListData, asString: UriList.create(uriListData) }]];
  const files = new Map();
  let remaining = maxBytes;
  for (const entry of entries) {
    if (!entry.stat.isFile()) continue;
    const id = randomUUID();
    files.set(id, entry);
    const fileData = { id, name: basename(entry.path), uri: entry.uri };
    items.push([getMediaOrTextMime(entry.path) ?? 'application/octet-stream', { id, fileData, asString: '' }]);
  }
  const plural = paths.length > 1 ? 's' : '';
  const defaults = [{ kind: 'uri.path.absolute', edit: {
    title: 'Insert Path' + plural, insertText: paths.join(' '),
  } }];
  if (entries.every(e => e.folder)) {
    defaults.push({ kind: 'uri.path.relative', edit: {
      title: 'Insert Relative Path' + plural,
      insertText: entries.map(e => relative(e.folder.uri.fsPath, e.path).split(sep).join('/') || '.').join(' '),
    } });
  }

  async function bytes({ path, stat }) {
    if (stat.size > remaining) throw new Error('Transferred files exceed 16 MiB');
    remaining -= stat.size;
    const file = await open(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    try {
      const unchanged = now => now.isFile() && now.dev === stat.dev && now.ino === stat.ino &&
        now.mtimeMs === stat.mtimeMs && now.size === stat.size;
      if (!unchanged(await file.stat())) throw new Error('Transferred file changed');
      const buffer = Buffer.alloc(stat.size);
      let offset = 0;
      while (offset < buffer.length) {
        const { bytesRead } = await file.read(buffer, offset, buffer.length - offset, offset);
        if (!bytesRead) throw new Error('Transferred file changed');
        offset += bytesRead;
      }
      if (!unchanged(await file.stat())) throw new Error('Transferred file changed');
      return VSBuffer.wrap(buffer);
    } finally { await file.close(); }
  }

  return {
    data: { items }, defaults,
    types: [...items.map(([type]) => type), ...(files.size ? ['files'] : [])],
    async resolve(id) {
      const file = files.get(id);
      if (!file) throw new Error('Unknown transferred file');
      return file.bytes ??= bytes(file);
    },
  };
}

// Clipboard images have a MIME type and generated filename, but no file URI.
// Give extensions bytes lazily through the same per-request checks as files.
export function clipboardImage({ mime, name, base64 }) {
  if (typeof mime !== 'string' || !/^image\/[a-z0-9.+-]+$/.test(mime) ||
      typeof name !== 'string' || !/^image\.[a-z0-9]+$/.test(name) ||
      typeof base64 !== 'string' || !base64 || base64.length > 4 * Math.ceil(maxBytes / 3)) return;
  const id = randomUUID();
  const fileData = { id, name };
  let bytes;
  return {
    data: { items: [[mime, { id, fileData, asString: '' }]] }, defaults: [], types: [mime, 'files'],
    resolve(key) {
      if (key !== id) throw new Error('Unknown clipboard image');
      if (!bytes) {
        const buffer = Buffer.from(base64, 'base64');
        if (!buffer.length || buffer.length > maxBytes || buffer.toString('base64') !== base64) {
          throw new Error('Invalid clipboard image');
        }
        bytes = VSBuffer.wrap(buffer);
      }
      return bytes;
    },
  };
}
