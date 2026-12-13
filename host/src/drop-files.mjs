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

// The drag comes from the native file manager or Explorer. An extension can
// resolve bytes only for a file in this gesture, never by sending a path.
export async function dropFiles(paths, folders) {
  if (!Array.isArray(paths) || !paths.length || paths.length > 64 ||
      paths.some(path => typeof path !== 'string' || !isAbsolute(path))) return;
  paths = [...new Set(paths)];
  const entries = await Promise.all(paths.map(async path => ({
    path, uri: URI.file(path), stat: await lstat(path), folder: containingFolder(folders, path),
  })));
  const uriListData = entries.map(e => e.uri);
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
    if (stat.size > remaining) throw new Error('Dropped files exceed 16 MiB');
    remaining -= stat.size;
    const file = await open(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    try {
      const unchanged = now => now.isFile() && now.dev === stat.dev && now.ino === stat.ino &&
        now.mtimeMs === stat.mtimeMs && now.size === stat.size;
      if (!unchanged(await file.stat())) throw new Error('Dropped file changed');
      const buffer = Buffer.alloc(stat.size);
      let offset = 0;
      while (offset < buffer.length) {
        const { bytesRead } = await file.read(buffer, offset, buffer.length - offset, offset);
        if (!bytesRead) throw new Error('Dropped file changed');
        offset += bytesRead;
      }
      if (!unchanged(await file.stat())) throw new Error('Dropped file changed');
      return VSBuffer.wrap(buffer);
    } finally { await file.close(); }
  }

  return {
    data: { items }, defaults,
    types: [...items.map(([type]) => type), ...(files.size ? ['files'] : [])],
    async resolve(id) {
      const file = files.get(id);
      if (!file) throw new Error('Unknown dropped file');
      return file.bytes ??= bytes(file);
    },
  };
}
