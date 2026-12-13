import { constants } from 'node:fs';
import { open, realpath } from 'node:fs/promises';
import { basename, isAbsolute } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { targetColumn } from './tabs.mjs';
import { decodeText } from './text-encoding.mjs';

const limit = 16 * 1024 * 1024;
const tooLarge = () => new Error('Diff sources are limited to 16 MiB and 100,000 lines per side');
const binary = () => new Error('Diff requires UTF-8, BOM-marked Unicode or text matching files.encoding on both sides');

function text(data, fallback) {
  if (typeof data !== 'string' && !(data instanceof Uint8Array)) throw new Error('No content for diff source');
  if (Buffer.byteLength(data) > limit) throw tooLarge();
  let value;
  try {
    value = typeof data === 'string' ? data : decodeText(data, fallback).text;
  } catch { throw binary(); }
  if (Buffer.byteLength(value) > limit) throw tooLarge();
  if (value.includes('\0') || !value.isWellFormed()) throw binary();
  let lines = 1;
  for (const _ of value.matchAll(/\r\n|\r|\n/g)) if (++lines > 100_000) throw tooLarge();
  return value;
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

export function createDiff({ docs, request }) {
  const pending = new Set();
  let active;

  async function source(uri) {
    if (uri.scheme !== 'file') {
      const doc = docs.virtual.get(uri.toString());
      return text(doc?.dirty ? doc.text : await docs.virtual.read(uri, true));
    }
    if (uri.authority || !isAbsolute(uri.fsPath)) throw new Error('Diff requires a local file URI');
    const path = docs.has(uri.fsPath) ? uri.fsPath : await realpath(uri.fsPath);
    const open = docs.text(path);
    return open === undefined ? text(await local(path), docs.encodingAt(path)) : text(open);
  }

  async function show([left, right, title, options], valid = () => true) {
    const original = URI.revive(left);
    const modified = URI.revive(right);
    if (!original?.scheme || !modified?.scheme) throw new Error('Diff requires two URIs');
    const [before, after] = await Promise.all([source(original), source(modified)]);
    if (!valid()) return;
    const message = {
      type: 'diff', original: original.toString(), modified: modified.toString(), before, after,
      title: title || [original, modified].map(uri => basename(uri.path) || uri.scheme).join(' ↔ '),
      column: targetColumn(Array.isArray(options) ? options[0] : options?.position),
      preserveFocus: !!(Array.isArray(options) ? options[1] : options)?.preserveFocus,
    };
    pending.add(message);
    try {
      if (!(await request(message)).ok) throw new Error('Could not open the diff editor');
    } finally { pending.delete(message); }
  }

  // The native tab snapshot precedes the command reply. Reuse the exact
  // provider results shown on screen without asking an extension to resolve
  // them again while the workbench is waiting on this event.
  async function sync(event) {
    const retained = new Set();
    for (const tab of event.tabs) {
      if (tab.kind !== 'diff') continue;
      retained.add(tab.original);
      retained.add(tab.modified);
      for (const item of pending) {
        if (item.original !== tab.original || item.modified !== tab.modified) continue;
        for (const [key, value] of [[tab.original, item.before], [tab.modified, item.after]]) {
          const uri = URI.parse(key, true);
          if (uri.scheme !== 'file') await docs.virtual.adopt(uri, value, true);
        }
      }
    }
    const current = event.tabs[event.active];
    active = current?.kind === 'diff' ? current : undefined;
    await docs.syncEditors(event);
    await docs.virtual.syncTabs(retained, new Set(event.tabs.filter(tab => tab.kind === 'virtual').map(tab => tab.uri)));
  }

  return { show, source, sync, active: () => active };
}
