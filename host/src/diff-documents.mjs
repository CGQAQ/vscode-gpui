import { isAbsolute, normalize } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { languageOf } from './modes.mjs';
import { openEncoding } from './text-encoding.mjs';
import { keyOf, sideKey } from './texts.mjs';

// The editor names what it reads from Git itself. Extensions know these texts
// by the addresses that the Git extension of VS Code gives them.
const revisions = {
  'code-gpui-head': () => 'HEAD', 'code-gpui-index': side => side === 'old' ? '~' : '', 'code-gpui-commit': (_, uri) => uri.query,
  'code-gpui-submodule': () => 'wt',
  'code-gpui-merge-base': () => ':1', 'code-gpui-merge-left': () => ':2', 'code-gpui-ours': () => ':2', 'code-gpui-merge-right': () => ':3',
};

// The window marks a text from Git of another computer so. The path is as that
// computer writes it.
const isFar = uri => uri.authority.startsWith('!');
const pathThere = path => /^\/[a-z]:/i.test(path) ? path.slice(1).replaceAll('/', '\\') : path;

export function resource(address, side) {
  const uri = URI.parse(address, true);
  const ref = revisions[uri.scheme]?.(side, uri);
  if (ref === undefined) return uri;
  const [path, authority] = isFar(uri) ? [pathThere(uri.path), ''] : [uri.fsPath, uri.authority];
  return uri.with({ scheme: 'git', authority, query: JSON.stringify({ path, ref }) });
}

export const plain = text => text.includes('\r') ? text.replace(/\r\n?/g, '\n') : text;

// A file comparison can outlive every normal editor for its modified side.
// Keep the immutable snapshots outside the live model map used by edits,
// file opens, saves, search and the next vscode.diff request.
export function createDiffDocuments({ docs, quiet, provided, add, update, send }) {
  const pending = new Map();
  const retained = new Map();
  const models = new Map();
  // What languages can be asked about, by the key of the side.
  const sides = new Map();
  let shown = [];
  // What other editors show, like the output.
  let shared = [];
  // The files of lists on the screen, by the versions of their comparisons.
  let listed = new Map();

  function snapshot(side, address, text, { version, encoding, languageId }) {
    if (typeof address !== 'string' || !address || typeof text !== 'string' || Buffer.byteLength(text) > 50 * 1024 * 1024
      || !text.isWellFormed() || text.includes('\0')) return;
    if (address.startsWith('file:') && (!address.startsWith('file:///') || /[?#]|%2f/i.test(address))) return;
    let uri;
    try { uri = resource(address, side); } catch { return; }
    if (uri.scheme === 'file') {
      const path = uri.fsPath;
      if (uri.authority || uri.query || uri.fragment || path.includes('\0') || !isAbsolute(path) || normalize(path) !== path
        || URI.file(path).toString() !== uri.toString()) return;
    }
    const path = keyOf(uri);
    return {
      side, address, path, uri, version, text, languageId: languageId ?? languageOf(uri.path, text),
      dirty: false, crlf: text.includes('\r\n'), encoding: openEncoding(encoding) ?? 'utf8',
    };
  }

  function stage({ tabId, original, modified, version, before, text, encoding }) {
    if (typeof tabId !== 'string' || !tabId || !Number.isSafeInteger(version) || version < 0) return;
    const old = snapshot('old', original, before, { version });
    const next = snapshot('new', modified, text, { version, encoding });
    if (old || next) pending.set(tabId, { version, original, modified, sides: [old, next] });
  }

  const owned = path => docs.has(path) || !!provided(path);

  function restore(path, delta) {
    const snapshot = retained.get(path);
    if (!snapshot || owned(path) || models.has(path)) return;
    models.set(path, snapshot);
    if (quiet.take(path)) (delta.removedDocuments ??= []).push(snapshot.uri);
    (delta.addedDocuments ??= []).push(add(snapshot, true));
  }

  // Only the immediately following tab snapshot can bind a staged resource.
  // Code OSS has one TextDocument per URI: a real model always takes priority,
  // then the newest remaining comparison, including hidden tabs.
  async function sync(views, delta) {
    shown = [...views.values()];
    for (const view of shown) {
      const staged = pending.get(view.id);
      if (staged && staged.modified === view.modified && staged.version === view.diffVersion) {
        view.sides ??= staged.sides;
        // The editor of a comparison shows its modified file.
        if (view.uri.scheme === 'file' || view.uri.scheme === 'vscode-remote') view.snapshot ??= staged.sides[1];
      }
    }
    pending.clear();
    await settle(delta);
    refresh();
  }

  /** The texts of editors that are no tabs. Those that stay keep their snapshot. */
  async function share(texts, delta) {
    const last = new Map(shared.map(text => [text.id, text]));
    shared = texts.map(({ id, side, address, text, version, languageId }) => {
      const same = last.get(id);
      if (same?.version === version && same.address === address) return same;
      return { id, address, version, snapshot: snapshot(side ?? 'new', address, text, { version, languageId }) };
    });
    await settle(delta);
  }

  /** The texts of lists as the window has them, by version. */
  function list(views) {
    const last = listed;
    listed = new Map(Object.entries(views).map(([version, texts]) => {
      const { sides: before = [], told } = last.get(version) ?? {};
      const sides = ['old', 'new'].map((name, i) => {
        const text = texts.find(text => text.side === name);
        return text && (before[i] ?? { ...text, crlf: text.text.includes('\r\n'), encoding: 'utf8' });
      });
      return [version, { diffVersion: Number(version), sides, told }];
    }));
    refresh();
  }

  async function settle(delta) {
    retained.clear();
    for (const snapshot of [...shared.map(text => text.snapshot), ...shown.flatMap(view => view.sides ?? [])]) {
      if (snapshot && (retained.get(snapshot.path)?.version ?? -1) <= snapshot.version) retained.set(snapshot.path, snapshot);
    }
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

  // Languages answer about the text that extensions have for an address. That
  // is the text of the comparison, unless its file has changed since then.
  function live(side) {
    const doc = docs.get(side.path) ?? provided(side.path) ?? models.get(side.path) ?? quiet.get(side.path);
    const last = side.last;
    if (!last || last.doc !== doc || last.version !== doc?.version) {
      side.last = { doc, version: doc?.version, same: !!doc && plain(doc.text) === (side.plain ??= plain(side.text)) };
    }
    return side.last.same ? doc : undefined;
  }

  /** Bring what languages can be asked about in line with the open texts. */
  function refresh() {
    const gone = new Set(sides.keys());
    for (const view of [...shown, ...listed.values()]) {
      if (!view.sides) continue;
      let changed = !view.told;
      const texts = view.sides.map((side, i) => {
        // An editor asks about its text by itself.
        const doc = side && !(i && view.editable) && live(side);
        if (!doc) return null;
        const path = sideKey(side.version, side.side, side.path);
        gone.delete(path);
        if (sides.get(path)?.languageId !== doc.languageId) {
          const { version, text, crlf, encoding } = side;
          sides.set(path, { path, version, text, crlf, encoding, languageId: doc.languageId, readonly: true, writable: false });
          changed = true;
        }
        return { path, languageId: doc.languageId };
      });
      changed ||= texts.some((text, i) => !text !== !view.told[i]);
      if (changed) send({ type: 'comparison', version: view.diffVersion, texts });
      view.told = texts;
    }
    for (const path of gone) sides.delete(path);
  }

  return { stage, sync, share, list, restore, take, refresh, get: path => models.get(path), side: path => sides.get(path),
    /** The languages of the sides of a comparison. */
    languages: view => (view?.sides ?? []).flatMap(side => side && live(side)?.languageId || []) };
}
