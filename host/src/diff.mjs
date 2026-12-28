import { constants } from 'node:fs';
import { open, realpath } from 'node:fs/promises';
import { basename, isAbsolute } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { comparingEditor } from './compared-editors.mjs';
import { comparesImages } from './custom-editors.mjs';
import { resource } from './diff-documents.mjs';
import { documentSettings } from './settings.mjs';
import { targetColumn } from './tabs.mjs';
import { decodeText } from './text-encoding.mjs';
import { fileKey } from './texts.mjs';

const limit = 50 * 1024 * 1024;
const imageLimit = 64 * 1024 * 1024;
const tooLarge = () => new Error('Diff sources are limited to 50 MiB and 1,000,000 lines per side');
const binary = () => Object.assign(
  new Error('Diff requires UTF-8, BOM-marked Unicode or text matching files.encoding on both sides'), { binary: true });

function text(data, fallback, encoding) {
  if (typeof data !== 'string' && !(data instanceof Uint8Array)) throw new Error('No content for diff source');
  if (Buffer.byteLength(data) > limit) throw tooLarge();
  let value;
  try {
    if (typeof data === 'string') {
      value = data;
    } else {
      const decoded = decodeText(data, fallback);
      value = decoded.text;
      encoding = decoded.encoding ?? (decoded.original.startsWith('\uFEFF') ? 'utf8bom' : 'utf8');
    }
  } catch { throw binary(); }
  if (Buffer.byteLength(value) > limit) throw tooLarge();
  if (value.includes('\0') || !value.isWellFormed()) throw binary();
  let lines = 1;
  for (const _ of value.matchAll(/\r\n|\r|\n/g)) if (++lines > 1_000_000) throw tooLarge();
  return { text: value, encoding };
}

async function local(path) {
  const file = await open(path, constants.O_RDONLY | constants.O_NONBLOCK);
  try {
    const info = await file.stat();
    if (!info.isFile()) throw new Error('Diff requires a regular file');
    if (info.size > limit) throw tooLarge();
    // Also bound the read if the file grows after stat.
    return Buffer.concat(await file.createReadStream({ autoClose: false, end: limit }).toArray());
  } finally { await file.close(); }
}

export function createDiff({ docs, request, configuration, editors = [] }) {
  const pending = new Set();
  let active;

  async function readSource(uri) {
    if (uri.scheme !== 'file') {
      // Files that aren't on this computer can be open as well.
      const key = fileKey(uri), own = key && docs.has(key) && docs.editorDocument(key);
      if (own) return text(own.text, undefined, own.encoding);
      const doc = docs.virtual.get(uri.toString());
      return text(doc?.dirty ? doc.text : await docs.virtual.read(uri, true));
    }
    if (uri.authority || !isAbsolute(uri.fsPath)) throw new Error('Diff requires a local file URI');
    const path = docs.has(uri.fsPath) ? uri.fsPath : await realpath(uri.fsPath);
    const doc = docs.editorDocument(path);
    return doc ? text(doc.text, undefined, doc.encoding) : text(await local(path), docs.encodingAt(path));
  }

  async function source(uri) {
    return (await readSource(uri)).text;
  }

  // A picture, sound or video that only its provider has. The window reads
  // files itself.
  async function image(uri) {
    if (uri.scheme === 'file') {
      if (uri.authority) throw new Error('Diff requires a local file URI');
      return;
    }
    const data = await docs.virtual.read(uri, true);
    if (data === undefined || data === null) throw new Error('No content for diff source');
    if (Buffer.byteLength(data) > imageLimit) throw new Error('Images, sounds and videos in a comparison are limited to 64 MiB per side');
    return Buffer.from(data).toString('base64');
  }

  /** Runs `use` with the text of the right side for an editor, if people can change it there. */
  function lend(uri, use) {
    return uri.scheme === 'file' || uri.scheme === 'untitled' || uri.scheme === 'debug' || fileKey(uri) ? use() : docs.virtual.lend(uri, use);
  }

  // `viewType` is the editor that the user chose instead of the usual one.
  async function show([left, right, title, options], valid = () => true, { viewType: chosen, insteadOf } = {}) {
    const original = URI.revive(left);
    const modified = URI.revive(right);
    if (!original?.scheme || !modified?.scheme) throw new Error('Diff requires two URIs');
    const settings = documentSettings(configuration, { path: modified.fsPath });
    const pictures = chosen ? chosen !== 'default' : comparesImages(settings, modified.path);
    const custom = binary => {
      if (chosen) return;
      const viewType = comparingEditor({ editors, settings, original, modified, binary });
      return viewType && { type: 'customDiff', viewType };
    };
    let contents = custom(false);
    if (!contents && pictures) {
      const [before, after] = await Promise.all([original, modified].map(image));
      contents = { type: 'imageDiff', before, after };
    }
    if (contents) return deliver(contents);
    return lend(modified, async editor => {
      try {
        const [before, { text: after, encoding: modifiedEncoding }] = await Promise.all([source(original),
          editor ? text(editor.text, undefined, editor.encoding) : readSource(modified)]);
        contents = { type: 'diff', before, after, modifiedEncoding, editor };
      } catch (error) {
        contents = error.binary && custom(true);
        if (!contents) throw error;
      }
      return deliver(contents);
    });

    async function deliver(contents) {
      if (!valid()) return;
      const message = {
        ...contents, original: original.toString(), modified: modified.toString(),
        title: title || [original, modified].map(uri => basename(uri.path) || uri.scheme).join(' ↔ '),
        column: targetColumn(Array.isArray(options) ? options[0] : options?.position),
        preserveFocus: !!(Array.isArray(options) ? options[1] : options)?.preserveFocus,
        insteadOf,
      };
      if (contents.type === 'diff') pending.add(message);
      try {
        if (!(await request(message)).ok) throw new Error('Could not open the diff editor');
      } finally { pending.delete(message); }
    }
  }

  // The native tab snapshot precedes the command reply. Reuse the exact
  // provider results shown on screen without asking an extension to resolve
  // them again while the workbench is waiting on this event.
  async function sync(event, listed) {
    const retained = new Set(listed);
    for (const tab of event.tabs) {
      // The texts behind the pages of an extension.
      if (tab.kind === 'images') {
        for (const [side, address] of [['old', tab.original], ['new', tab.modified]]) retained.add(resource(address, side).toString());
      }
      if (tab.kind !== 'diff') continue;
      retained.add(tab.original);
      retained.add(tab.modified);
      for (const item of pending) {
        if (item.original !== tab.original || item.modified !== tab.modified) continue;
        for (const [key, value] of [[tab.original, item.before], [tab.modified, item.after]]) {
          const uri = URI.parse(key, true);
          // The window tells the texts of files, as for one on this computer.
          if (!fileKey(uri)) await docs.virtual.adopt(uri, value, true);
        }
      }
    }
    const current = event.tabs[event.active];
    active = current?.kind === 'diff' ? current : undefined;
    await docs.syncEditors(event);
    // The editor of such a text can be inside of a comparison.
    const texts = event.tabs.flatMap(tab => [tab, ...tab.inside ?? []]).filter(tab => tab.kind === 'virtual');
    await docs.virtual.syncTabs(retained, new Set(texts.flatMap(({ uri, waiting = [] }) => [uri, ...waiting])));
  }

  return { show, source, read: readSource, sync, active: () => active };
}
