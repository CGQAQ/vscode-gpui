import { createRequire } from 'node:module';
import { Worker } from 'node:worker_threads';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { Limiter } from 'vs/base/common/async.js';
import { roles } from './themes.mjs';

const scopeName = s => typeof s === 'string' && /^[\w.+-]{1,256}$/.test(s);
const localRequire = createRequire(import.meta.url);

export function createGrammars(extensions) {
  const entries = [], languages = new Map();
  for (const extension of extensions) {
    const items = extension.contributes?.grammars;
    if (!Array.isArray(items) || extension.extensionLocation?.scheme !== 'file') continue;
    for (const item of items) {
      if (entries.length >= 512) break;
      if (!scopeName(item?.scopeName) || typeof item.path !== 'string' || item.path.length > 4096) continue;
      const { scopeName: scope, language, path } = item;
      const injectTo = Array.isArray(item.injectTo) ? item.injectTo.slice(0, 32).filter(scopeName) : [];
      entries.push({ scopeName: scope, root: extension.extensionLocation.fsPath, path, injectTo });
      if (scopeName(language)) languages.set(language, scope);
    }
  }

  // Only keep a compiled grammar cache, never a document snapshot. Limit
  // concurrent regex programs and terminate a stalled match outside V8.
  const jobs = new Limiter(1);
  let worker;
  function start() {
    const w = new Worker(TEXTMATE_WORKER, {
      eval: true, resourceLimits: { maxOldGenerationSizeMb: 128 },
      workerData: {
        entries, roles: Array.from(roles),
        textmate: localRequire.resolve('vscode-textmate'),
        onig: localRequire.resolve('vscode-oniguruma'),
        wasm: localRequire.resolve('vscode-oniguruma/release/onig.wasm'),
      },
    });
    w.on('error', () => {});
    w.on('exit', () => { if (worker === w) worker = undefined; });
    return w;
  }

  async function tokenize(language, text, token = CancellationToken.None) {
    const scope = languages.get(language);
    if (!scope || !text || text.length > 2 * 1024 * 1024 ||
        Buffer.byteLength(text) > 2 * 1024 * 1024 || jobs.size > 12) return;
    return jobs.queue(async () => {
      if (token.isCancellationRequested) return;
      const w = worker ??= start();
      w.ref();
      let timer, cancellation, listener, stopped;
      try {
        return await new Promise(resolve => {
          const stop = () => {
            worker = undefined;
            void w.terminate();
            resolve();
          };
          timer = setTimeout(stop, 1500);
          cancellation = token.onCancellationRequested(stop);
          listener = rows => resolve(rows);
          w.once('message', listener);
          stopped = () => resolve();
          w.once('exit', stopped);
          w.postMessage({ scope, text });
        });
      } finally {
        clearTimeout(timer);
        cancellation?.dispose();
        w.off('message', listener);
        w.off('exit', stopped);
        w.unref();
      }
    }).catch(() => undefined);
  }
  return { enabled: languages.size > 0, tokenize };
}

// Higher-priority semantic tokens win. Keep both uncovered ends of any
// syntax token crossing a more specific semantic range.
export function combineTokens(rows, semantic, range) {
  if (!rows) return semantic;
  const legend = [...(semantic?.legend ?? [])];
  const indices = new Map(legend.map((role, i) => [role, i]));
  const data = [], input = semantic?.data ?? [];
  let line = 0, column = 0, lastLine = 0, lastColumn = 0;
  let offset = 0;
  function next() {
    if (offset >= input.length) return;
    const [delta, start, length, type, flags] = input.slice(offset, offset + 5);
    offset += 5;
    line += delta;
    column = (delta ? 0 : column) + start;
    return { line, start: column, end: column + length, type, flags };
  }
  function emit(row, start, end, type, flags = 0) {
    if (end <= start || data.length >= 500_000) return;
    if (typeof type === 'string') {
      if (!type) return;
      if (!indices.has(type)) indices.set(type, legend.push(type) - 1);
      type = indices.get(type);
    }
    data.push(row - lastLine, row === lastLine ? start - lastColumn : start, end - start, type, flags);
    lastLine = row;
    lastColumn = start;
  }
  let item = next();
  for (let row = range.startLineNumber - 1; row < Math.min(rows.length, range.endLineNumber); ++row) {
    const left = row + 1 === range.startLineNumber ? range.startColumn - 1 : 0;
    const right = row + 1 === range.endLineNumber ? range.endColumn - 1 : Infinity;
    let cursor = left;
    for (const [from, to, role] of rows[row]) {
      const end = Math.min(to, right);
      while (item?.line === row && item.start < end) {
        emit(row, Math.max(cursor, from), item.start, role);
        emit(row, item.start, item.end, item.type, item.flags);
        cursor = item.end;
        item = next();
      }
      emit(row, Math.max(cursor, from), end, role);
    }
  }
  return { legend, data };
}
