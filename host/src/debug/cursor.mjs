import { URI } from 'vs/base/common/uri.js';
import { isAnyFile } from '../texts.mjs';
import { fileSource } from './source.mjs';

// DAP uses one-based positions. A debug: URI must belong to this session's
// current stack or loaded sources. Never reinterpret an adapter label as a file.
export function cursorLocation(session, { path, uri, line, column }) {
  if (![line, column].every(n => Number.isSafeInteger(n) && n >= 1)) return;
  if (uri) {
    if (!session || typeof uri !== 'string' || !uri.startsWith('debug:')) return;
    const info = session.sourceForUri(uri) ?? session.loaded.forUri(URI.parse(uri));
    const key = info && session.generated.remember(session, info);
    if (key) return { key, source: info.source, uri, line, column };
  } else if (typeof path === 'string' && isAnyFile(path) && !path.includes('\0')) {
    const source = session?.localSource(path) ?? fileSource(path);
    return { key: path, source, path, line, column };
  }
}

// This is a session-private overlay on DAP setBreakpoints. The persistent
// breakpoint model, extension events and other adapters never see a new point.
// Always restore the latest user choices, including edits made during the run.
export class RunToCursor {
  #sync;
  #target;
  #clearing;

  constructor(sync) { this.#sync = sync; }
  get key() { return this.#target?.key; }
  get installing() { return this.#target?.installing; }
  get restoring() { return this.#clearing; }

  begin(location, frame) {
    if (this.#target || this.#clearing) return;
    // Only disambiguate columns on the line where execution is paused.
    const sameLine = frame?.line === location.line &&
      (location.path ? frame.path === location.path : frame.uri === location.uri);
    return this.#target = {
      key: location.key,
      point: { line: location.line, column: sameLine ? location.column : undefined },
      installing: !!frame,
    };
  }

  merge(key, rows) {
    if (!this.#target || key !== this.key) return;
    const { point } = this.#target;
    const existing = rows.findIndex(row => row.line === point.line && row.column === point.column &&
      !row.logMessage && !row.condition && !row.hitCondition);
    return existing >= 0 ? existing : rows.push(point) - 1;
  }

  async run(location, frame, current, resume) {
    if (this.#clearing) await this.#clearing;
    if (!current()) return;
    const target = this.begin(location, frame);
    if (!target) return;
    let running = false;
    try {
      const binding = await this.#sync(target.key);
      if (!current() || this.#target !== target) return;
      if (binding?.verified !== true) throw new Error(binding?.message || 'Cannot bind a breakpoint at the cursor.');
      target.installing = false;
      await resume();
      running = true;
    } catch (error) {
      // A newer stop or a shutdown may have retired the pending request.
      if (this.#target === target) throw error;
    } finally {
      if (!running && this.#target === target) await this.clear();
    }
  }

  async clear() {
    const target = this.#target;
    if (!target) return this.#clearing;
    this.#target = undefined;
    this.#clearing = this.#sync(target.key);
    try {
      await this.#clearing;
    } finally {
      this.#clearing = undefined;
    }
  }
}
