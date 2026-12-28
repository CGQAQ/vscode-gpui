import { createRequire } from 'node:module';
import { Worker } from 'node:worker_threads';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { Limiter } from 'vs/base/common/async.js';
import { findMatchingThemeRule } from 'vs/workbench/services/textMate/common/TMHelper.js';
import { roles } from './themes.mjs';

const scopeName = s => typeof s === 'string' && /^[\w.+-]{1,256}$/.test(s);
const localRequire = createRequire(import.meta.url);

const usualLine = 20000;

// How long the worker may take to start and to compile a grammar, and how long
// it may say nothing afterwards, in milliseconds.
const starting = 10_000, silent = 3000;

// The window colors these with Tree-sitter, and needs no grammar for them.
const native = new Set(['c', 'cpp', 'css', 'cuda-cpp', 'dockercompose', 'go', 'html', 'javascript', 'javascriptreact',
  'json', 'jsonc', 'jsonl', 'markdown', 'python', 'rust', 'shellscript', 'snippets', 'typescript', 'typescriptreact', 'yaml']);
// The grammar must also hide the colors of Tree-sitter below these.
const covered = new Set([...native, 'scss', 'less']);

export function createGrammars(extensions) {
  const entries = [], languages = new Map(), targets = new Set();
  function collect() {
    entries.length = 0;
    languages.clear();
    targets.clear();
    for (const extension of extensions) {
      const items = extension.contributes?.grammars;
      if (!Array.isArray(items) || extension.extensionLocation?.scheme !== 'file') continue;
      for (const item of items) {
        if (entries.length >= 512) break;
        if (!scopeName(item?.scopeName) || typeof item.path !== 'string' || item.path.length > 4096) continue;
        const { scopeName: scope, language, path } = item;
        const injectTo = Array.isArray(item.injectTo) ? item.injectTo.slice(0, 32).filter(scopeName) : [];
        const { tokenTypes, balancedBracketScopes, unbalancedBracketScopes } = item;
        entries.push({ scopeName: scope, root: extension.extensionLocation.fsPath, path, injectTo,
          tokenTypes, balancedBracketScopes, unbalancedBracketScopes });
        for (const target of injectTo) targets.add(target);
        if (scopeName(language)) languages.set(language, { scope, overlay: false });
      }
    }
    for (const [language, scope] of TEXTMATE_BUILTINS.languages) {
      if (!languages.has(language) && !native.has(language)) languages.set(language, { scope, overlay: false });
    }
    // A contributed base wins. Register a fallback only for a targeted scope
    // (including parent scopes, as in Code - OSS TMGrammarFactory).
    if (targets.size) {
      for (const [language, scope] of TEXTMATE_BUILTINS.languages) {
        if (languages.has(language)) continue;
        const parts = scope.split('.');
        if (parts.some((_, i) => targets.has(parts.slice(0, i + 1).join('.')))) {
          languages.set(language, { scope, overlay: true });
        }
      }
    }
  }
  collect();

  // Only keep a compiled grammar cache, never a document snapshot. Limit
  // concurrent regex programs and terminate a stalled match outside V8.
  const jobs = new Limiter(1);
  let worker, log;
  const builtins = new Map(TEXTMATE_BUILTINS.languages);
  // Rules that change native colors, and all rules for the other languages.
  let theme = [], complete = [], revision = '[[],[]]';
  function setTheme(rules, all = rules) {
    const next = JSON.stringify([rules, all]);
    if (next === revision) return false;
    revision = next;
    theme = rules;
    complete = all;
    // A rule stack carries its old theme's palette indices. Terminate the
    // isolated worker to discard them and cancel any pending tokenization.
    drop();
    return true;
  }
  function drop() {
    void worker?.terminate();
    worker = undefined;
  }
  /** Look at the grammars again, because there are more extensions. */
  function renew() {
    collect();
    drop();
  }
  /** Write down in a file what the grammars look for, or stop with that. */
  function logTo(path) {
    log = path;
    drop();
  }
  function start() {
    const w = new Worker(TEXTMATE_WORKER, {
      eval: true, resourceLimits: { maxOldGenerationSizeMb: 128 },
      workerData: {
        entries, builtins: TEXTMATE_BUILTINS.entries, roles: Array.from(roles), theme, complete, log,
        textmate: localRequire.resolve('vscode-textmate'),
        onig: localRequire.resolve('vscode-oniguruma'),
        wasm: localRequire.resolve('vscode-oniguruma/release/onig.wasm'),
      },
    });
    w.on('error', () => {});
    w.on('exit', () => { if (worker === w) worker = undefined; });
    return w;
  }

  // Lines of `longest` or more characters stay plain. With `scopes`, for a
  // page that has colors of its own, the rows have the scopes of each token
  // and don't depend on the theme.
  async function tokenize(language, text, token = CancellationToken.None, longest = usualLine, scopes = false) {
    const active = theme;
    const grammar = languages.get(language) ?? ((active.length || scopes) && builtins.has(language)
      ? { scope: builtins.get(language), builtin: true } : undefined);
    return grammar && ask({ ...grammar, covers: covered.has(language), text, scopes, longest: longest > 0 ? longest : usualLine }, token);
  }

  /**
   * Where a bracket has no partner: in strings and comments, and where the
   * grammar says so. A flat list with the line, start and end of each part.
   */
  async function unpaired(language, text, token = CancellationToken.None, longest = usualLine) {
    const scope = languages.get(language)?.scope ?? builtins.get(language);
    return scope && ask({ scope, text, unpaired: true, longest: longest > 0 ? longest : usualLine }, token);
  }

  /** The scopes at one place, also where the native parser colors the text. */
  async function inspect(language, text, line, character) {
    const scope = languages.get(language)?.scope ?? builtins.get(language);
    const found = scope && await ask({ scope, text, line, character });
    if (!found) return;
    const rule = findMatchingThemeRule({ tokenColors: theme }, found.scopes, false);
    return { ...found, rule: rule ? { scope: rule.rawSelector, settings: rule.settings } : undefined };
  }

  async function ask(message, token = CancellationToken.None) {
    const active = theme, { text } = message;
    if (!text || text.length > 2 * 1024 * 1024 ||
        Buffer.byteLength(text) > 2 * 1024 * 1024 || jobs.size > 12) return;
    return jobs.queue(async () => {
      if (token.isCancellationRequested || active !== theme) return;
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
          const wait = time => {
            clearTimeout(timer);
            timer = setTimeout(stop, time);
          };
          // To write everything down takes longer.
          wait(log ? 30_000 : starting);
          cancellation = token.onCancellationRequested(stop);
          listener = reply => reply?.alive ? wait(log ? 30_000 : silent) : resolve(active === theme ? reply : undefined);
          w.on('message', listener);
          stopped = () => resolve();
          w.once('exit', stopped);
          w.postMessage(message);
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
  return { get enabled() { return !!(languages.size || theme.length); }, setTheme, tokenize, unpaired, inspect, renew, log: logTo };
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
    for (const [from, to, syntax, , applied = true] of rows[row]) {
      // Native parsers retain all unaffected runs of built-in languages.
      const role = applied ? syntax : '';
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
