import { watchFile, unwatchFile } from 'node:fs';
import { readFile, stat } from 'node:fs/promises';
import { languageOf } from './modes.mjs';
import { decodeText, mostText } from './text-encoding.mjs';
import { fileUri as uriOf } from './texts.mjs';
import { say } from './words.mjs';

// Files that extensions read through openTextDocument. No editor opens for
// them, and like in Code - OSS they are let go after a while.
const life = 3 * 60_000, most = 50;

// `far` finds the way to a file of another computer, and to nothing else.
export function createQuietDocuments({ known, shown, add, update, announce, language, tell, newest, encodingAt, usualCrlf, inWorkspace, log, far = () => {} }) {
  const held = new Map(), opening = new Map();
  // How many comparisons need a file whose text no editor shows.
  const wanted = new Map();
  const stays = path => wanted.has(path) || shown(path);

  async function bytesOf(path) {
    const there = far(path);
    if (there) return there.read(mostText);
    const meta = await stat(path);
    if (!meta.isFile()) throw new Error('It is not a file');
    if (meta.size > mostText) throw new Error('The file is too large');
    return readFile(path);
  }

  async function read(path) {
    const bytes = await bytesOf(path);
    if (bytes.subarray(0, 512).includes(0) && ![0xff, 0xfe].includes(bytes[0])) {
      throw new Error(say('File seems to be binary and cannot be opened as text'));
    }
    let text, encoding;
    try {
      ({ text, encoding } = decodeText(bytes, encodingAt(path)));
    } catch (error) {
      if (!(error instanceof TypeError)) throw error;
      // Bytes that don't fit are shown as signs, and can't be written back.
      text = new TextDecoder().decode(bytes);
    }
    // The same as in the window, so that an editor shows the same document.
    const crlf = text.includes('\n') ? !/(?:^|[^\r])\n/.test(text) : usualCrlf(path, languageOf(path, text));
    return { path, text: crlf ? text : text.replaceAll('\r\n', '\n'), dirty: false, crlf, encoding: encoding ?? 'utf8' };
  }

  function take(path) {
    const entry = held.get(path);
    if (!entry) return;
    clearTimeout(entry.timer);
    entry.leave?.();
    held.delete(path);
    tell(path);
    return entry.doc;
  }

  function release(path) {
    const entry = held.get(path);
    // An editor beside those of the tabs still has it.
    if (entry && stays(path)) return entry.timer = later(path);
    if (take(path)) announce({ removedDocuments: [uriOf(path)] }).catch(log);
  }

  function later(path) {
    const timer = setTimeout(release, life, path);
    timer.unref();
    return timer;
  }

  function keep(path, doc) {
    const entry = { doc, timer: later(path) };
    const changed = () => refresh(path).catch(log), there = far(path);
    if (there) entry.leave = there.watch(changed);
    else if (!inWorkspace(path)) {
      watchFile(path, { interval: 2000, persistent: false }, changed);
      entry.leave = () => unwatchFile(path, changed);
    }
    held.set(path, entry);
    tell(path, doc.version);
    const oldest = held.size > most && [...held.keys()].find(path => !stays(path));
    if (oldest) release(oldest);
  }

  async function load(path) {
    const doc = await read(path).catch(error => {
      throw new Error('cannot open ' + uriOf(path) + '. Detail: ' + error.message);
    });
    // An editor or another caller can be faster.
    if (known(path) || held.has(path)) return;
    Object.assign(doc, { version: newest(path) + 1, languageId: languageOf(path, doc.text) });
    keep(path, doc);
    await announce({ addedDocuments: [add(doc)] });
    language(doc.languageId);
  }

  async function open(path) {
    if (known(path) || held.has(path)) return;
    if (!opening.has(path)) opening.set(path, load(path).finally(() => opening.delete(path)));
    return opening.get(path);
  }

  /** Keep the text of a file until the returned function runs. */
  async function hold(path) {
    await open(path);
    wanted.set(path, (wanted.get(path) ?? 0) + 1);
    let isHeld = true;
    return () => {
      if (!isHeld) return;
      isHeld = false;
      const left = wanted.get(path) - 1;
      if (left) wanted.set(path, left);
      else wanted.delete(path);
    };
  }

  // A deleted file keeps its last text until the document goes.
  async function refresh(path) {
    const entry = held.get(path);
    const next = entry && await read(path).catch(() => undefined);
    if (!next || held.get(path) !== entry || (next.text === entry.doc.text && next.crlf === entry.doc.crlf)) return;
    const prev = entry.doc;
    entry.doc = { ...prev, ...next, version: prev.version + 1 };
    tell(path, entry.doc.version);
    await update(uriOf(path), prev, entry.doc);
  }

  async function setReadonly(path, readonly) {
    const entry = held.get(path), prev = entry?.doc;
    if (!entry) return;
    entry.doc = { ...prev, readonly };
    await update(uriOf(path), prev, entry.doc);
  }

  /** An editor that shows the document later has this language, too. */
  async function setLanguage(path, languageId) {
    const entry = held.get(path), prev = entry.doc;
    entry.doc = { ...prev, languageId, chosenLanguage: languageId };
    await update(uriOf(path), prev, entry.doc);
    language(languageId);
  }

  return {
    open, hold, take, refresh, setLanguage, setReadonly, get: path => held.get(path)?.doc,
    changed: paths => Promise.all(paths.filter(path => held.has(path)).map(refresh)),
  };
}
