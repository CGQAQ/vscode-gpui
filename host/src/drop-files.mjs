import { randomUUID } from 'node:crypto';
import { constants } from 'node:fs';
import { lstat, open } from 'node:fs/promises';
import { basename, isAbsolute, relative, sep } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { UriList } from 'vs/base/common/dataTransfer.js';
import { getMediaOrTextMime } from 'vs/base/common/mime.js';
import { extUri, relativePath } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { isAddress, isThere } from './remote/authorities.mjs';
import { say } from './words.mjs';
import { containingFolder } from './workspace.mjs';

const maxBytes = 16 * 1024 * 1024;

// Paths come from a drop or an approved native paste. An extension can
// resolve bytes only for a file in this gesture, never by sending a path.
// `part` is the place of a symbol that was dragged out of Outline.
// `service` finds the files that aren't on this computer, by their addresses.
export async function transferFiles(paths, { folders, service }, part) {
  const isKnown = path => typeof path === 'string' && (isAbsolute(path) || isAddress(path) && isThere(URI.parse(path, true)));
  if (!Array.isArray(paths) || !paths.length || paths.length > 64 || !paths.every(isKnown)) return;
  paths = [...new Set(paths)];
  const all = folders();
  const entries = await Promise.all(paths.map(async path => isAbsolute(path)
    ? { path, uri: URI.file(path), stat: await lstat(path), folder: containingFolder(all, path) }
    : await elsewhere(URI.parse(path, true))));

  async function elsewhere(uri) {
    const folder = all.find(folder => extUri.isEqualOrParent(uri, URI.revive(folder.uri)));
    return { uri, path: uri.path, folder, far: await service().stat(uri) };
  }
  const uriListData = entries.map(e => part ? e.uri.with({ fragment: part }) : e.uri);
  const items = [['text/uri-list', { id: randomUUID(), uriListData, asString: UriList.create(uriListData) }]];
  const files = new Map();
  let remaining = maxBytes;
  for (const entry of entries) {
    if (!(entry.far?.isFile ?? entry.stat?.isFile())) continue;
    const id = randomUUID();
    files.set(id, entry);
    const fileData = { id, name: basename(entry.path), uri: entry.uri };
    items.push([getMediaOrTextMime(entry.path) ?? 'application/octet-stream', { id, fileData, asString: '' }]);
  }
  // As in VS Code, the path from the folder of the workspace comes first.
  const several = paths.length > 1, defaults = [];
  const inside = entries.filter(e => e.folder);
  const short = ({ far, folder, uri, path }) => (far ? relativePath(URI.revive(folder.uri), uri)
    : relative(folder.uri.fsPath, path).split(sep).join('/')) || '.';
  if (inside.length) {
    defaults.push({ kind: 'uri.path.relative', edit: {
      title: several ? say('Insert Relative Paths') : say('Insert Relative Path'), insertText: inside.map(short).join(' '),
    } });
  }
  defaults.push({ kind: 'uri.path.absolute', edit: {
    title: entries.some(e => e.far) ? several ? say('Insert Uris') : say('Insert Uri')
      : several ? say('Insert Paths') : say('Insert Path'),
    insertText: entries.map(e => e.far ? e.uri.toString() : e.path).join(' '),
  } });

  async function farBytes({ uri, far }) {
    const tooMuch = () => { throw new Error('Transferred files exceed 16 MiB'); };
    if (far.size > remaining) tooMuch();
    const { mtime, size, value } = await service().readFile(uri, { limits: { size: remaining } });
    if (mtime !== far.mtime || size !== far.size) throw new Error('Transferred file changed');
    // Not every extension knows the size of its files before.
    remaining -= value.byteLength;
    if (remaining < 0) tooMuch();
    return value;
  }

  async function bytes({ path, stat, uri, far }) {
    if (far) return farBytes({ uri, far });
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

const isText = value => typeof value === 'string' && value.length <= 4 * maxBytes;

// Text of another program, in the forms that it gave.
export function droppedTexts(texts) {
  const plain = texts?.['text/plain'], link = texts?.['text/uri-list'];
  if (!isText(plain) || !plain) return;
  const items = ['text/plain', 'text/html', 'text/uri-list'].filter(type => isText(texts[type]))
    .map(type => [type, { id: randomUUID(), asString: texts[type] }]);
  // As in VS Code, an address isn't offered as text too.
  const defaults = [];
  if (isText(link) && link) {
    const uri = URI.parse(link), isFile = uri.scheme === 'file';
    items.at(-1)[1].uriListData = [uri];
    defaults.push({ kind: 'uri.path.absolute', edit: isFile ? { title: say('Insert Path'), insertText: uri.fsPath } : { title: say('Insert Uri'), insertText: link } });
  } else defaults.push({ kind: 'text.plain', edit: { title: say('Insert Plain Text'), insertText: plain } });
  return { data: { items }, defaults, types: items.map(([type]) => type), resolve() { throw new Error('Unknown dropped file'); } };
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
