// Exercise the bundled runtime with an empty PATH and isolated state.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, realpathSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { searchPrograms } from '../host/build-search.mjs';

const repo = resolve(import.meta.dirname, '..');
const staging = process.argv[2] === '--windows-bundle' && process.argv[3];
// Ordinary tests run this too, so that it does not fall behind.
const unpacked = process.argv[2] === '--unpacked';
if (process.argv.length !== 2 && !((staging && process.argv.length === 4) || (unpacked && process.argv.length === 3))) {
  throw new Error('Usage: node scripts/smoke-package.mjs [--windows-bundle <directory> | --unpacked]');
}
const windows = !!staging || process.platform === 'win32';
const contents = staging ? resolve(staging) : windows
  ? join(repo, 'dist', 'Code GPUI')
  : join(repo, 'dist', 'Code GPUI.app', 'Contents');
const runtime = unpacked ? process.execPath : join(contents, windows ? 'bin/node.exe' : 'MacOS/node');
if (!unpacked) assert.match(readFileSync(join(contents, 'Resources/Notices/Code-OSS-ThirdPartyNotices.txt'), 'utf8'),
  /TypeScript-TmLanguage/);
const host = unpacked ? join(repo, 'host/dist/host.mjs') : join(contents, 'Resources/host/dist/host.mjs');

// Computers that build for others can be slow.
const patience = 120_000;

function temporary(prefix) {
  // Match URI.fsPath and the native workbench's drive-letter normalization.
  return realpathSync(mkdtempSync(join(tmpdir(), prefix))).replace(/^[A-Z]:/, drive => drive.toLowerCase());
}

function environment(folder) {
  return {
    ...(process.platform === 'win32' ? { SystemRoot: process.env.SystemRoot, WINDIR: process.env.WINDIR,
      USERPROFILE: folder, LOCALAPPDATA: folder, APPDATA: folder, TMP: folder, TEMP: folder } : {}),
    HOME: folder, PATH: '', CODE_GPUI_DATA_DIR: join(folder, 'state'),
  };
}

const dir = temporary('gpui-bundle-');
const path = join(dir, 'file.txt');
const text = 'Hello from GPUI';
writeFileSync(path, text);
// What extensions search with. A build of the sources gets it when the app starts.
for (const file of unpacked ? [] : searchPrograms(process.platform, process.arch)) {
  const found = execFileSync(join(contents, 'Resources/host', file), ['--vimgrep', '\\bGPUI$', dir],
    { env: environment(dir), encoding: 'utf8', windowsHide: true, timeout: patience });
  assert.equal(found, `${path}:1:12:${text}\n`);
}
const child = spawn(runtime, [
  '--experimental-vm-modules', host, dir, join(repo, 'examples/workbench-extension'),
  join(repo, 'examples/javascript-snippets'), join(repo, 'examples/browser-worker'),
  join(repo, 'host/test/signature-fixture'), join(repo, 'host/test/completion-api-fixture'),
  join(repo, 'host/test/document-symbol-fixture'), join(repo, 'host/test/workspace-symbol-fixture'),
  join(repo, 'host/test/formatting-fixture'), join(repo, 'host/test/selection-range-fixture'),
  join(repo, 'host/test/inlay-fixture'), join(repo, 'host/test/highlights-fixture'),
  join(repo, 'host/test/color-fixture'), join(repo, 'host/test/semantic-fixture'),
  join(repo, 'host/test/lens-fixture'), join(repo, 'host/test/inline-fixture'),
  join(repo, 'host/test/replace-fixture'),
  join(repo, 'examples/language-models/client'), join(repo, 'examples/language-models/provider'),
  join(repo, 'host/test/builtin-injection-fixture'),
], {
  cwd: dir, env: environment(dir), windowsHide: true,
  stdio: ['pipe', 'pipe', 'inherit'], timeout: patience,
});
const exited = once(child, 'close');
const send = event => child.stdin.write(JSON.stringify(event) + '\n');
const document = {
  type: 'document', path, text, active: true, dirty: false, languageId: 'plaintext', version: 1,
  anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 5 },
};
const js = (name, text = 'pair()', from = 5, to = from) => {
  const path = join(dir, name + '.js');
  writeFileSync(path, text);
  send({ ...document, languageId: 'javascript', path, text,
    anchor: { line: 0, character: from }, activePosition: { line: 0, character: to } });
  return path;
};
let blobWorker = false, counted = false;
let lensSelected = false, inlineAccepted = false, replaced = false;
let edited = false, expanded = false, signature = false, queried = false, formatted = false, highlighted = false;
try {
  for await (const line of createInterface({ input: child.stdout })) {
    const msg = JSON.parse(line);
    assert.doesNotMatch(msg.type, /^chat/);
    if (msg.type === 'ready') {
      assert.equal(msg.extensions[0].id, 'code-gpui.workbench-extension');
      assert.equal(msg.extensions[1].id, 'code-gpui.javascript-snippets');
      send(document);
      send({ type: 'command', id: 'gpui.countWords', args: [] });
    } else if (msg.type === 'message' && msg.text === '1 word') {
      if (!blobWorker) {
        blobWorker = true;
        send({ type: 'command', id: 'gpui.countWordsInBlob', args: [] });
      } else {
        send({ type: 'command', id: 'gpui.uppercaseSelection', args: [] });
      }
      continue;
    }
    if (msg.type === 'message' && msg.level === 'error') throw new Error(msg.text);
    if (msg.type === 'edit' && !edited) {
      assert.equal(msg.text, 'HELLO from GPUI');
      send({ ...document, text: msg.text, version: 2, dirty: true });
      send({ type: 'result', requestId: msg.requestId, ok: true });
      edited = true;
      send({ type: 'command', id: 'editor.action.insertSnippet',
        args: [{ name: 'Log a named value', langId: 'javascript' }] });
    } else if (msg.type === 'edit' && !expanded) {
      assert.equal(msg.text, 'console.log("value", value); from GPUI');
      assert.deepEqual(msg.tabstops.map(stop => stop.index), [1, 1, 0]);
      send({ type: 'result', requestId: msg.requestId, ok: true });
      expanded = true;
      js('signatures');
      send({ type: 'command', id: 'test.signatureApi', args: [] });
    } else if (msg.type === 'message' && expanded && !signature) {
      assert.deepEqual(JSON.parse(msg.text), ['pair(😀left, right)', [13, 18], true]);
      signature = true;
      // As in VS Code, there are no snippets right after a bracket.
      js('test', 'pair( )', 6);
      send({ type: 'command', id: 'test.completionApi', args: [{ count: 1 }] });
    } else if (msg.type === 'message' && signature && !queried) {
      const result = JSON.parse(msg.text);
      assert.equal(result.list, true);
      assert.deepEqual(result.resolved, ['alpha']);
      assert.equal(result.items[0].detail, 'Resolved alpha');
      assert.ok(result.items.some(item => item.label.label === 'loglevel' && item.snippet));
      queried = true;
      const path = js('symbols', 'class Animal {\n  /*🐈*/ speak() {}\n}\nconst answer = 42;');
      send({ type: 'documentSymbols', path, session: 1, version: 1 });
    } else if (msg.type === 'documentSymbols') {
      assert.deepEqual(msg.items.map(item => item.name), ['Animal', 'speak', 'answer']);
      assert.deepEqual(msg.items[1].start, { line: 1, character: 9 });
      send({ type: 'workspaceSymbols', session: 2, query: 'grt' });
    } else if (msg.type === 'workspaceSymbols') {
      assert.equal(msg.items[0].name, 'greet');
      send({ type: 'resolveWorkspaceSymbol', session: 2, index: 0 });
    } else if (msg.type === 'workspaceSymbol') {
      assert.equal(msg.item.name, 'greet');
      assert.deepEqual(msg.item.start, { line: 1, character: 16 });
      const path = js('formatting', 'let x=1; let y=2;\n', 17, 9);
      send({ type: 'format', path, part: true });
    } else if (msg.type === 'edit' && queried) {
      assert.equal(msg.text, 'let x=1; let y = 2;\n');
      // The window moves the selection along with the text.
      assert.deepEqual(msg.selection.before.map(p => p.character), [17, 9]);
      formatted = true;
      send({ type: 'result', requestId: msg.requestId, ok: true });
      const path = js('select', '/*🐈*/ wrap(value);\n', 14);
      send({ type: 'selectionRanges', session: 3, path, version: 1, position: { line: 0, character: 14 } });
    } else if (msg.type === 'selectionRanges') {
      assert.deepEqual(msg.items.map(i => i.start.character), [12, 11, 7, 0, 0]);
      const path = js('inlays', 'const size = scale(42);\n');
      send({ type: 'inlayHints', session: 4, path, version: 1,
        start: { line: 0, character: 0 }, end: { line: 1, character: 0 } });
    } else if (msg.type === 'inlayHints') {
      assert.deepEqual(msg.items.map(i => i.label), [': number', 'value:']);
      const path = js('highlights', 'let count = 1;\n/*🐈*/ count += count;\n');
      send({ type: 'documentHighlights', session: 5, path, version: 1, position: { line: 0, character: 5 } });
    } else if (msg.type === 'documentHighlights') {
      assert.deepEqual(msg.items.map(i => i.kind), [3, 3, 2]);
      highlighted = true;
      const path = js('colors', 'const palette = ["#ff6633", "#33bbff"];\n');
      send({ type: 'documentColors', session: 6, path, version: 1 });
    } else if (msg.type === 'documentColors') {
      assert.deepEqual(msg.items.map(i => i.range.start.character), [18, 29]);
      assert.equal(msg.items[0].color.red, 1);
      const path = js('tokens', 'const value = scale(42);\n');
      send({ type: 'semanticTokens', session: 7, path, version: 1,
        start: { line: 0, character: 0 }, end: { line: 1, character: 0 } });
    } else if (msg.type === 'semanticTokens') {
      if (msg.session === 7) {
        assert.deepEqual(msg.legend, ['@tm/0/#A5D6FF', '@tm/0/#8B949E']);
        assert.deepEqual(msg.data, [0, 6, 5, 0, 1, 0, 8, 5, 1, 0]);
        const path = js('injection', 'const n = 42; // TODO\n');
        send({ type: 'semanticTokens', session: 70, path, version: 1,
          start: { line: 0, character: 0 }, end: { line: 1, character: 0 } });
        continue;
      }
      assert.equal(msg.session, 70);
      assert.deepEqual(msg.legend, ['function']);
      assert.deepEqual(msg.data, [0, 17, 4, 0, 0]);
      const path = js('lenses', 'function greet() {}\n');
      send({ type: 'codeLenses', session: 8, path, version: 1 });
    } else if (msg.type === 'codeLenses') {
      assert.deepEqual(msg.items.map(i => i.title), ['Select greet', 'Go to end']);
      send({ type: 'runCodeLens', session: msg.session, index: 0 });
    } else if (msg.type === 'selection' && msg.path === join(dir, 'lenses.js')) {
      assert.equal(msg.anchor.character, 9);
      assert.equal(msg.activePosition.character, 14);
      lensSelected = true;
      const path = js('inline', 'hel', 3);
      send({ type: 'inlineCompletions', session: 9, path, version: 1, position: { line: 0, character: 3 } });
    } else if (msg.type === 'inlineCompletions') {
      assert.deepEqual(msg.items.map(i => i.text), ['loWorld()', 'pMe()']);
      send({ type: 'shownInlineCompletion', session: 9, index: 0 });
      send({ type: 'acceptInlineCompletion', session: 9, index: 0, partial: 'word' });
    } else if (msg.type === 'inlineCompletionEdit') {
      assert.equal(msg.text, msg.version === 1 ? 'helloWorld' : 'helloWorld()');
      send({ ...document, path: msg.path, languageId: 'javascript', text: msg.text, dirty: true,
        version: msg.version + 1, anchor: msg.position, activePosition: msg.position });
      send({ type: 'result', requestId: msg.requestId, ok: true });
      if (msg.version === 1) {
        assert.equal(msg.remaining, '()');
        send({ type: 'acceptInlineCompletion', session: 9, index: 0 });
      }
    } else if (msg.type === 'message' && msg.text === 'Inline accepted helloWorld()') {
      inlineAccepted = true;
      const path = js('replace', 'consolee', 3);
      send({ type: 'complete', session: 10, path, version: 1, position: { line: 0, character: 3 } });
    } else if (msg.type === 'completions' && msg.session === 10) {
      const { label, id } = msg.items.find(item => item.preselect), position = { line: 0, character: 3 };
      assert.equal(label, 'console');
      send({ type: 'acceptCompletion', session: 10, id, version: 1, position, anchor: position, alternative: true });
    } else if (msg.type === 'completionEdit' && msg.session === 10) {
      assert.equal(msg.text, 'console');
      assert.equal(msg.position.character, 7);
      send({ type: 'result', requestId: msg.requestId, ok: true });
      replaced = true;
      js('markers', '// FIXME this TODO');
      send({ type: 'command', id: 'gpui.countMarkers', args: [] });
    } else if (msg.type === 'message' && replaced && !counted) {
      assert.equal(msg.text, '1 TODO and 1 FIXME. First marker on line 1.');
      counted = true;
      child.stdin.end();
    }
  }
  const [code] = await exited;
  assert.equal(code, 0);
  assert.ok(edited);
  assert.ok(expanded);
  assert.ok(signature && queried && formatted && highlighted && lensSelected && inlineAccepted && replaced && counted);
  console.log('Bundled Node verified browser modules, file and Blob workers, edits, snippets, signatures, completions, symbols, formatting, smart selection, inlay hints, highlights, document colors, semantic tokens, built-in grammar injections, CodeLens, partial inline suggestions, completion replacement and an offline model/tool round trip.');
} finally {
  if (child.exitCode === null) child.kill();
  rmSync(dir, { force: true, recursive: true, maxRetries: 3 });
}

// A clean workspace with just the packaged language service, no supplied extensions.
async function checkBuiltIn(languageId, filename, text, expected, triggerCharacter) {
  const folder = temporary('gpui-language-');
  const path = join(folder, filename);
  if (languageId === 'json') {
    writeFileSync(join(folder, 'local.json'), JSON.stringify({
      type: 'object', properties: { enabled: { type: 'boolean' } },
    }));
  }
  const position = { line: 0, character: text.length };
  writeFileSync(path, text);
  const service = spawn(runtime, [
    '--experimental-vm-modules', host, folder,
  ], {
    cwd: folder, windowsHide: true, env: { ...environment(folder),
      CODE_GPUI_BUILTIN_TYPESCRIPT: '1', CODE_GPUI_BUILTIN_JSON: '1',
      CODE_GPUI_BUILTIN_CSS: '1', CODE_GPUI_BUILTIN_EMMET: '1',
      CODE_GPUI_BUILTIN_HTML: '1', CODE_GPUI_BUILTIN_MARKDOWN: '1',
    },
    stdio: ['pipe', 'pipe', 'inherit'], timeout: patience,
  });
  const exited = once(service, 'close');
  const send = message => service.stdin.write(JSON.stringify(message) + '\n');
  let completed = false, previewed = false;
  try {
    for await (const line of createInterface({ input: service.stdout })) {
      const msg = JSON.parse(line);
      if (msg.type === 'message' && msg.level === 'error') throw new Error(msg.text);
      if (msg.type === 'ready') {
        assert.deepEqual(msg.extensions, []);
        send({ ...document, path, text, languageId, anchor: position, activePosition: position });
        send({ type: 'complete', path, version: 1, position, session: 1, triggerCharacter, automatic: !!triggerCharacter });
      } else if (msg.type === 'completions') {
        assert.ok(msg.items.some(item => item.label === expected));
        completed = true;
        if (languageId === 'markdown') send({ type: 'command', id: 'markdown.showPreviewToSide', args: [] });
        else service.stdin.end();
      } else if (msg.type === 'panel' && msg.html.includes('data-settings=')) {
        assert.equal(msg.viewType, 'markdown.preview');
        assert.equal(msg.serializer, 'vscode.markdown-language-features');
        assert.ok(msg.html.includes('[home]('));
        previewed = true;
        service.stdin.end();
      }
    }
    assert.equal((await exited)[0], 0);
    assert.ok(completed);
    if (languageId === 'markdown') assert.ok(previewed);
    console.log('Bundled ' + languageId + ' verified completion' + (previewed ? ' and preview' : '') + ' in a clean profile.');
  } finally {
    if (service.exitCode === null) service.kill();
    rmSync(folder, { force: true, recursive: true, maxRetries: 3 });
  }
}

await checkBuiltIn('typescript', 'example.ts', 'const api = { enabled: true }; api.', 'enabled', '.');
await checkBuiltIn('json', 'config.json', '{"$schema":"./local.json", "en', 'enabled');
await checkBuiltIn('css', 'style.css', '.card { display: gri', 'grid');
await checkBuiltIn('markdown', 'notes.md', '[home](', 'notes.md');
await checkBuiltIn('html', 'page.html', '<arti', 'article');
await checkBuiltIn('html', 'emmet.html', 'ul>li.item$*2', 'ul>li.item$*2');
await checkBuiltIn('html', 'style.html', '<style>.card { display: gri', 'grid');
await checkBuiltIn('html', 'script.html', '<script>document.', 'getElementById', '.');

async function checkTextMate() {
  const folder = temporary('gpui-grammar-');
  const path = join(folder, 'sample.quartz');
  const text = 'let "😀" <42> /* block\nTODO more */';
  writeFileSync(path, text);
  const service = spawn(runtime, [
    '--experimental-vm-modules', host, folder, join(repo, 'host/test/grammar-fixture'),
  ], {
    windowsHide: true, cwd: folder, env: environment(folder),
    stdio: ['pipe', 'pipe', 'inherit'], timeout: patience,
  });
  const exited = once(service, 'close');
  const send = msg => service.stdin.write(JSON.stringify(msg) + '\n');
  let opened = false, enabled = false, requested = false, checked = false;
  try {
    for await (const line of createInterface({ input: service.stdout })) {
      const msg = JSON.parse(line);
      if (msg.type === 'message' && msg.level === 'error') throw new Error(msg.text);
      if (msg.type === 'ready') {
        send({ type: 'document', languageId: 'quartz', path, active: true, explicitLanguage: true,
          text, version: 1, dirty: false });
        opened = true;
      }
      // A grammar can register before the host is ready to receive documents.
      if (msg.type === 'refreshSemanticTokens') enabled = msg.enabled;
      if (opened && enabled && !requested) {
        requested = true;
        send({ type: 'semanticTokens', path, version: 1, session: 1,
          start: { line: 0, character: 0 }, end: { line: 1, character: 12 } });
      } else if (msg.type === 'semanticTokens') {
        // How the first theme paints a keyword, a number and a function.
        const colors = ['#C586C0', '#B5CEA8', '#D2A8FF'].map(color => '@tm/0/' + color);
        const spans = [];
        let row = 0, col = 0;
        for (let i = 0; i < msg.data.length; i += 5) {
          row += msg.data[i];
          col = (msg.data[i] ? 0 : col) + msg.data[i + 1];
          const token = msg.legend[msg.data[i + 3]];
          if (colors.includes(token)) spans.push([row, col, msg.data[i + 2], token]);
        }
        assert.deepEqual(spans, [[0, 0, 3, colors[0]], [0, 10, 2, colors[1]], [1, 0, 4, colors[2]]]);
        checked = true;
        service.stdin.end();
      }
    }
    assert.equal((await exited)[0], 0);
    assert.ok(checked, 'No tokens from the packaged grammar worker');
    console.log('Bundled TextMate and Oniguruma verified embedded and injected scopes.');
  } finally {
    if (service.exitCode === null) service.kill();
    rmSync(folder, { force: true, recursive: true, maxRetries: 3 });
  }
}

await checkTextMate();
