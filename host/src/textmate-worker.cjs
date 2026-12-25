// The parent supplies package paths from the application, never the workspace.
// Grammars are data files. Parse and match them outside the extension host loop.
const { workerData, parentPort } = require('node:worker_threads');
const { appendFileSync, readFileSync, realpathSync, statSync } = require('node:fs');
const { relative, resolve, isAbsolute, sep } = require('node:path');
const tm = require(workerData.textmate);
const onig = require(workerData.onig);
const { gunzipSync } = require('node:zlib');
// The editor opens files up to 16 MB.
let notes = [], room = 15 * 1024 * 1024;
const onigLib = onig.loadWASM({ data: readFileSync(workerData.wasm), print: text => notes.push(text) }).then(() => {
  onig.setDefaultDebugCall(!!workerData.log);
  return {
    createOnigScanner: patterns => new onig.OnigScanner(patterns),
    createOnigString: text => new onig.OnigString(text),
  };
});
function writeNotes() {
  if (!workerData.log || !notes.length) return;
  if (room > 0) {
    let text = notes.join('\n') + '\n';
    room -= Buffer.byteLength(text);
    if (room <= 0) text = '// The log is full.\n';
    appendFileSync(workerData.log, text);
  }
  notes = [];
}
const maxGrammar = 8 * 1024 * 1024;
let remaining = 32 * 1024 * 1024;

function read(item) {
  if (item.gzip) {
    return gunzipSync(Buffer.from(item.gzip, 'base64'), { maxOutputLength: maxGrammar }).toString();
  }
  const root = realpathSync(item.root);
  const file = realpathSync(resolve(root, item.path));
  const local = relative(root, file);
  if (isAbsolute(local) || local === '..' || local.startsWith('..' + sep)) return;
  const meta = statSync(file);
  if (!meta.isFile() || meta.size > Math.min(remaining, maxGrammar)) return;
  remaining -= meta.size;
  return readFileSync(file, 'utf8');
}

function createRegistry(entries) {
  const descriptors = new Map(entries.map(item => [item.scopeName, item]));
  const injected = new Map();
  for (const { scopeName, injectTo } of descriptors.values()) {
    for (const target of injectTo) {
      const list = injected.get(target) ?? [];
      list.push(scopeName);
      injected.set(target, list);
    }
  }
  return new tm.Registry({
    onigLib,
    getInjections(name) {
      const parts = name.split('.');
      return [...new Set(parts.flatMap((_, i) => injected.get(parts.slice(0, i + 1).join('.')) ?? []))];
    },
    async loadGrammar(scopeName) {
      const item = descriptors.get(scopeName);
      if (!item) return null;
      try {
        const raw = read(item)?.replace(/^\uFEFF/, '');
        if (!raw) return null;
        const result = tm.parseRawGrammar(raw, /^\s*</.test(raw) ? 'grammar.plist' : 'grammar.json');
        return result.scopeName === scopeName ? result : null;
      } catch { return null; }
    },
  });
}

const registry = createRegistry([...workerData.builtins, ...workerData.entries]);

// What the packages of the grammars say about their tokens. The last one of a
// scope wins, as in the registry.
const kinds = { other: 0, comment: 1, string: 2, regex: 3 };
const strings = (list, usual) => Array.isArray(list) && list.every(item => typeof item === 'string') ? list : usual;
const configurations = new Map([...workerData.builtins, ...workerData.entries].map(item => {
  const own = item.tokenTypes && typeof item.tokenTypes === 'object' ? Object.entries(item.tokenTypes) : [];
  const types = own.filter(([, type]) => Object.hasOwn(kinds, type)).map(([scope, type]) => [scope, kinds[type]]);
  return [item.scopeName, {
    tokenTypes: Object.fromEntries(types),
    balancedBracketSelectors: strings(item.balancedBracketScopes, ['*']),
    unbalancedBracketSelectors: strings(item.unbalancedBracketScopes, []),
  }];
}));
const hasTypes = scope => Object.keys(configurations.get(scope)?.tokenTypes ?? {}).length > 0;
/** A registry keeps the first form of a grammar, so all of them come from here. */
async function load(registry, scope) {
  const configuration = configurations.get(scope);
  return configuration && registry.loadGrammarWithConfiguration(scope, 1, configuration);
}
let baseline, whole;

// Let the pinned TextMate engine resolve nested scopes, inherited rules
// and direct-parent selectors. Its binary metadata has nine foreground bits.
// Leave two palette slots for defaults and use an otherwise unused color
// to distinguish a missing rule from an explicit black foreground.
function installTheme(registry, settings) {
  if (!settings.length) return;
  const colors = new Set(settings.map(rule => rule.settings.foreground?.toUpperCase()).filter(Boolean));
  if (colors.size > 509) return;
  let fallback, n = 0;
  do { fallback = '#' + (n++).toString(16).padStart(6, '0').toUpperCase(); } while (colors.has(fallback));
  registry.setTheme({ settings: [{ settings: { foreground: fallback } }, ...settings] });
  return registry.getColorMap().map(color => color === fallback ? undefined : color);
}
const changes = installTheme(registry, workerData.theme);

// Languages without native colors take everything from the theme.
function wholeTheme() {
  if (workerData.complete.length === workerData.theme.length) return { registry, palette: changes };
  if (!whole) {
    const own = createRegistry([...workerData.builtins, ...workerData.entries]);
    whole = { registry: own, palette: installTheme(own, workerData.complete) };
  }
  return whole;
}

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

// The TextMate API does not annotate which grammar produced each token.
// Compare scope stacks to the same pinned grammar without contributions.
// Unchanged tokens still supply full syntax to the extension API when a
// match exists, but must never repaint the native editor's other ranges.
function differs(a, b) {
  return a.length !== b.length || a.some((s, i) => s !== b[i]);
}

// Regexes are compiled when they are first used, which can take a line over its
// limit. The second time they are there. A line that is still too slow stays
// plain, and the next one goes on from the same state, as in Code - OSS.
const lineLimit = 500;
function twice(run) {
  const result = run();
  return result.stoppedEarly ? run() : result;
}

// The window stops a worker that says nothing for a while.
let said = 0;
function alive() {
  if (Date.now() - said < 200) return;
  said = Date.now();
  parentPort.postMessage({ alive: true });
}

async function scopeRows({ scope, text }) {
  const grammar = await load(registry, scope);
  if (!grammar) return;
  const rows = [], lines = text.split(/\r\n?|\n/);
  if (lines.length > 50_000) return;
  let state = tm.INITIAL, count = 0;
  for (const line of lines) {
    if (line.length > 32_768) return;
    alive();
    const result = twice(() => grammar.tokenizeLine(line, state, lineLimit));
    if (result.stoppedEarly || (count += result.tokens.length) > 50_000) return;
    state = result.ruleStack;
    rows.push(result.tokens.map(token => [Math.min(line.length, token.endIndex), token.scopes]));
  }
  return rows;
}

// The type of a token and whether brackets count there, in its metadata.
const typeBits = 0x300, bracketBit = 0x400;

async function unpaired({ scope, text, longest }) {
  const grammar = await load(registry, scope);
  if (!grammar) return;
  const found = [], lines = text.split(/\r\n?|\n/);
  if (lines.length > 50_000) return;
  let state = tm.INITIAL, count = 0;
  for (const [row, line] of lines.entries()) {
    if (line.length >= longest) continue;
    alive();
    const result = twice(() => grammar.tokenizeLine2(line, state, lineLimit));
    if (result.stoppedEarly) continue;
    state = result.ruleStack;
    const { tokens } = result;
    if ((count += tokens.length / 2) > 100_000) return;
    let from;
    for (let i = 0; i <= tokens.length; i += 2) {
      const counts = i === tokens.length || (tokens[i + 1] & (typeBits | bracketBit)) === bracketBit;
      if (!counts) from ??= tokens[i];
      else if (from !== undefined) {
        const end = Math.min(line.length, tokens[i] ?? line.length);
        if (end > from) found.push(row, from, end);
        from = undefined;
      }
    }
  }
  return found;
}

// `covers` says that the window has colored the text with a parser of its own.
async function tokenize({ scope, text, overlay, builtin, covers, longest }) {
  if (builtin && !changes) return;
  const all = !overlay && !builtin;
  const { registry: source, palette } = all ? wholeTheme() : { registry, palette: changes };
  const grammar = await load(source, scope);
  if (!grammar) return;
  const ownTypes = hasTypes(scope);
  const base = overlay && await (baseline ??= createRegistry(workerData.builtins)).loadGrammar(scope);
  if (overlay && !base) return;
  const rows = [];
  let state = tm.INITIAL, original = tm.INITIAL, count = 0, baseCount = 0, applied = all;
  const lines = text.split(/\r\n?|\n/);
  if (lines.length > 50_000) return;
  const plain = line => rows.push(line ? [[0, line.length, '', 0, false]] : []);
  for (const line of lines) {
    if (line.length >= longest) {
      plain(line);
      continue;
    }
    alive();
    const result = twice(() => grammar.tokenizeLine(line, state, lineLimit));
    if (result.stoppedEarly) {
      plain(line);
      continue;
    }
    if ((count += result.tokens.length) > 100_000) return;
    // The public API exposes scopes and styles separately. Start both
    // passes with the same line state. Styled tokens can merge adjacent
    // scopes, including those needed by $tokensAtPosition.
    const styled = palette && twice(() => grammar.tokenizeLine2(line, state, lineLimit));
    if (styled?.stoppedEarly) {
      plain(line);
      continue;
    }
    state = result.ruleStack;
    let prior, cursor = 0, styleIndex = 0;
    if (base) {
      prior = twice(() => base.tokenizeLine(line, original, lineLimit));
      if (prior.stoppedEarly || (baseCount += prior.tokens.length) > 100_000) return;
      original = prior.ruleStack;
    }
    const row = [];
    for (const token of result.tokens) {
      const start = token.startIndex, end = Math.min(line.length, token.endIndex);
      if (start >= end) continue;
      if (/[\uDC00-\uDFFF]/.test(line[start]) || /[\uDC00-\uDFFF]/.test(line[end])) return;
      let [role, type] = classify(token.scopes);
      let changed = all;
      if (styled) {
        const data = styled.tokens;
        while (data[styleIndex + 2] <= start) styleIndex += 2;
        if (data[styleIndex] > start || data[styleIndex + 2] < end) return;
        const metadata = data[styleIndex + 1];
        if (ownTypes) type = (metadata & typeBits) >>> 8;
        const foreground = palette[(metadata >>> 15) & 511];
        const fontStyle = (metadata >>> 11) & 15;
        // Text without a rule has the usual color of the editor.
        if (!foreground && all) role = fontStyle || covers && /\S/.test(line.slice(start, end)) ? 'text' : '';
        if (foreground || fontStyle || role === 'text') {
          role = '@tm/' + fontStyle.toString(16) + '/' + (foreground ?? role);
          changed = true;
        }
      }
      if (prior && !changed) {
        while (prior.tokens[cursor]?.endIndex <= start) ++cursor;
        for (let i = cursor; prior.tokens[i]?.startIndex < end; ++i) {
          if (differs(token.scopes, prior.tokens[i].scopes)) { changed = true; break; }
        }
      }
      applied ||= changed;
      row.push([start, end, role, type, changed]);
    }
    rows.push(row);
  }
  if (applied) return rows;
}

async function inspect({ scope, text, line, character }) {
  const grammar = await load(registry, scope);
  const rows = text.split(/\r\n?|\n/);
  if (!grammar || line >= rows.length) return;
  let state = tm.INITIAL;
  for (let row = 0; row < line; ++row) {
    alive();
    const result = twice(() => grammar.tokenizeLine(rows[row], state, lineLimit));
    if (!result.stoppedEarly) state = result.ruleStack;
  }
  const { tokens } = twice(() => grammar.tokenizeLine(rows[line], state, lineLimit));
  const token = tokens.findLast(({ startIndex }) => startIndex <= character);
  if (!token) return;
  const { scopes, startIndex: start, endIndex } = token;
  return { scopes, start, end: Math.min(rows[line].length, endIndex), kind: classify(scopes)[1] };
}

parentPort.on('message', async message => {
  const work = message.line !== undefined ? inspect : message.unpaired ? unpaired : message.scopes ? scopeRows : tokenize;
  try { parentPort.postMessage(await work(message)); }
  catch { parentPort.postMessage(undefined); }
  try { writeNotes(); } catch { room = 0; }
});
