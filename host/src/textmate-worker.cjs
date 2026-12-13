// The parent supplies package paths from the application, never the workspace.
// Grammars are data files. Parse and match them outside the extension host loop.
const { workerData, parentPort } = require('node:worker_threads');
const { readFileSync, realpathSync, statSync } = require('node:fs');
const { relative, resolve, isAbsolute, sep } = require('node:path');
const tm = require(workerData.textmate);
const onig = require(workerData.onig);
const descriptors = new Map(workerData.entries.map(item => [item.scopeName, item]));
const injected = new Map();
for (const { scopeName, injectTo } of descriptors.values()) {
  for (const target of injectTo) {
    const list = injected.get(target) ?? [];
    list.push(scopeName);
    injected.set(target, list);
  }
}
let remaining = 32 * 1024 * 1024;
const registry = new tm.Registry({
  onigLib: onig.loadWASM(readFileSync(workerData.wasm)).then(() => ({
    createOnigScanner: patterns => new onig.OnigScanner(patterns),
    createOnigString: text => new onig.OnigString(text),
  })),
  getInjections: name => injected.get(name) ?? [],
  async loadGrammar(scopeName) {
    const item = descriptors.get(scopeName);
    if (!item) return null;
    try {
      const root = realpathSync(item.root);
      const file = realpathSync(resolve(root, item.path));
      const local = relative(root, file);
      if (isAbsolute(local) || local === '..' || local.startsWith('..' + sep)) return null;
      const meta = statSync(file);
      if (!meta.isFile() || meta.size > Math.min(remaining, 8 * 1024 * 1024)) return null;
      remaining -= meta.size;
      const raw = readFileSync(file, 'utf8').replace(/^\uFEFF/, '');
      const result = tm.parseRawGrammar(raw, /^\s*</.test(raw) ? 'grammar.plist' : 'grammar.json');
      return result.scopeName === scopeName ? result : null;
    } catch { return null; }
  },
});

// Keep the most specific recognizable role. Embedded expressions can reopen
// normal syntax inside strings, while escapes retain the enclosing token type.
function classify(scopes) {
  let role = '', type = 0;
  for (let i = 1; i < scopes.length; ++i) {
    const scope = scopes[i];
    if (/^meta\.embedded\b/.test(scope)) { role = ''; type = 0; continue; }
    if (/^(?:string\.(?:regexp|regex)|regexp)\b/.test(scope)) type = 3;
    else if (/^comment\b/.test(scope)) type = 1;
    else if (/^string\b/.test(scope)) type = 2;
    for (const [prefix, name] of workerData.roles) {
      if (scope === prefix || scope.startsWith(prefix + '.')) { role = name; break; }
    }
  }
  return [role, type];
}

async function tokenize({ scope, text }) {
  const grammar = await registry.loadGrammar(scope);
  if (!grammar) return;
  const rows = [];
  let state = tm.INITIAL, count = 0;
  const lines = text.split(/\r\n?|\n/);
  if (lines.length > 50_000) return;
  for (const line of lines) {
    if (line.length > 32_768) return;
    const result = grammar.tokenizeLine(line, state, 50);
    if (result.stoppedEarly || (count += result.tokens.length) > 50_000) return;
    state = result.ruleStack;
    const row = [];
    for (const token of result.tokens) {
      const start = token.startIndex, end = Math.min(line.length, token.endIndex);
      if (start >= end) continue;
      if (/[\uDC00-\uDFFF]/.test(line[start]) || /[\uDC00-\uDFFF]/.test(line[end])) return;
      row.push([start, end, ...classify(token.scopes)]);
    }
    rows.push(row);
  }
  return rows;
}

parentPort.on('message', async message => {
  try { parentPort.postMessage(await tokenize(message)); }
  catch { parentPort.postMessage(undefined); }
});
