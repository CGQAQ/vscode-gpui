import { extname, isAbsolute, normalize } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import languages from './file-languages.json' with { type: 'json' };
import { detectMode } from './modes.mjs';
import { openEncoding } from './text-encoding.mjs';

// A file comparison can outlive every normal editor for its modified side.
// Keep the immutable snapshots outside the live model map used by edits,
// file opens, saves, search and the next vscode.diff request.
export function createDiffDocuments({ docs, add, update }) {
  const pending = new Map();
  const retained = new Map();
  const models = new Map();

  function stage({ tabId, modified, version, text, encoding }) {
    if (typeof tabId !== 'string' || !tabId || typeof modified !== 'string' || !modified.startsWith('file:///')
      || /[?#]|%2f/i.test(modified) || !Number.isSafeInteger(version) || version < 0
      || typeof text !== 'string' || Buffer.byteLength(text) > 16 * 1024 * 1024
      || !text.isWellFormed() || text.includes('\0')) return;
    let uri;
    try { uri = URI.parse(modified, true); } catch { return; }
    const path = uri.fsPath;
    if (uri.authority || uri.query || uri.fragment || path.includes('\0') || !isAbsolute(path) || normalize(path) !== path
      || URI.file(path).toString() !== uri.toString()) return;
    const extension = extname(path).slice(1).toLowerCase();
    const fallback = Object.hasOwn(languages, extension) ? languages[extension] : 'plaintext';
    pending.set(tabId, {
      modified, path, uri, version, text, languageId: detectMode(path, text) ?? fallback,
      dirty: false, crlf: text.includes('\r\n'), encoding: openEncoding(encoding) ?? 'utf8',
    });
  }

  function restore(path, delta) {
    const snapshot = retained.get(path);
    if (!snapshot || docs.has(path) || models.has(path)) return;
    models.set(path, snapshot);
    (delta.addedDocuments ??= []).push(add(snapshot, true));
  }

  // Only the immediately following tab snapshot can bind a staged resource.
  // Code OSS has one TextDocument per URI: a real model always takes priority,
  // then the newest remaining comparison, including hidden tabs.
  async function sync(views, delta) {
    retained.clear();
    for (const view of views.values()) {
      const staged = pending.get(view.id);
      if (staged && staged.modified === view.modified && staged.version === view.diffVersion) {
        view.snapshot ??= staged;
      }
      const snapshot = view.snapshot;
      if (snapshot && (retained.get(snapshot.path)?.version ?? -1) < snapshot.version) {
        retained.set(snapshot.path, snapshot);
      }
    }
    pending.clear();
    for (const [path, prev] of models) {
      const next = retained.get(path);
      if (next === prev) continue;
      if (next && next.version > prev.version) {
        models.set(path, next);
        await update(next.uri, prev, next);
      } else {
        // Closing a newer comparison may expose an older revision. Rebind
        // in a single delta so versions stay monotonic on each TextDocument.
        models.delete(path);
        (delta.removedDocuments ??= []).push(prev.uri);
      }
    }
    for (const path of retained.keys()) restore(path, delta);
  }

  function take(path) {
    const snapshot = models.get(path);
    models.delete(path);
    return snapshot;
  }

  return { stage, sync, restore, take, get: path => models.get(path) };
}
