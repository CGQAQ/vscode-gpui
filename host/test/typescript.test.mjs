import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, project, launch, suggestions } from './helpers.mjs';

const builtin = resolve('builtin/typescript');
const pos = (line, character) => ({ line, character });

async function editor(t, setup = () => {}) {
  const p = project(t);
  const write = (name, text) => writeFileSync(join(p.root, name), text);
  setup(write, p.root, p);
  const h = await launch(t, p, builtin);
  let active, version = 0, session = 0;
  function edit(name, text, caret = pos(0, 0), focus = true) {
    const doc = {
      type: 'document', path: join(p.root, name), text, version: ++version,
      languageId: 'plaintext', active: focus, dirty: true, activePosition: caret, anchor: caret,
    };
    if (focus) active = doc;
    h.send(doc);
    return doc;
  }
  async function ask(feature, position) {
    h.send({ type: 'language', feature, path: active.path, version: active.version, position });
    return h.next('lookup');
  }
  const { suggest, accept } = suggestions(h);
  async function signature() {
    h.send({
      type: 'signature', session: ++session, path: active.path, version: active.version,
      position: active.activePosition,
    });
    return h.next('signatures');
  }
  return { ...p, h, edit, ask, suggest, accept, signature, write };
}

test('built-in TypeScript links the names of JSX tags', async t => {
  const { h, edit } = await editor(t);
  const doc = edit('view.tsx', 'const view = <ul>\n  <Item.Row key="a">b</Item.Row>\n</ul>;', pos(1, 8));
  const linked = async (line, character) => {
    h.send({ type: 'linkedEditing', session: line * 100 + character, path: doc.path, version: doc.version, position: pos(line, character) });
    const { ranges, word } = await h.next('linkedEditing');
    if (ranges.length) assert.ok(new RegExp(`^${word}$`).test('Item.Row'));
    return ranges;
  };
  assert.deepEqual(await linked(1, 8), [
    { start: pos(1, 3), end: pos(1, 11) }, { start: pos(1, 23), end: pos(1, 31) },
  ]);
  assert.deepEqual(await linked(2, 4), [
    { start: pos(0, 14), end: pos(0, 16) }, { start: pos(2, 2), end: pos(2, 4) },
  ]);
  assert.deepEqual(await linked(1, 14), []);
  await h.stop();
});

test('built-in TypeScript sees disk imports, unsaved changes, CRLF and UTF-16 positions', async t => {
  const lib = '/** Sum two numbers */\r\nexport function add(a: number, b: number) { return a + b; }';
  const { root, h, edit, ask, signature } = await editor(t, write => write('math.ts', lib));
  const first = "import { add } from './math';\r\n";
  const line = '/* 🌈 */ add(1, 2)';
  edit('app.ts', first + line, pos(1, line.indexOf('2')));
  const cursor = pos(1, line.indexOf('add') + 1);
  const hover = await ask('hover', cursor);
  assert.match(hover.markdown, /add\(a: number, b: number\): number/);
  assert.match(hover.markdown, /Sum two numbers/);
  const def = (await ask('definition', cursor)).links[0];
  assert.equal(def.targetUri, fileUri(join(root, 'math.ts')));
  assert.deepEqual(def.targetSelectionRange, { start: pos(1, 16), end: pos(1, 19) });
  const refs = (await ask('references', cursor)).links;
  assert.ok(refs.some(r => r.targetUri === def.targetUri));
  assert.ok(refs.some(r => r.targetSelectionRange.start.line === 1 &&
    r.targetSelectionRange.start.character === line.indexOf('add')));
  const help = await signature();
  assert.equal(help.activeParameter, 1);
  const sig = help.signatures[0];
  assert.equal(sig.label.slice(...sig.parameters[1].label), 'b: number');
  edit('math.ts', lib.replaceAll('number', 'string'), undefined, false);
  assert.match((await ask('hover', cursor)).markdown, /add\(a: string, b: string\): string/);
  assert.equal(readFileSync(join(root, 'math.ts'), 'utf8'), lib);
  await h.stop();
});

test('built-in JavaScript member completions include standard libraries and accept a partial identifier', async t => {
  const { h, edit, suggest, accept } = await editor(t);
  const source = "const api = { enabled: true, name: 'local' }; api.";
  const doc = edit('test.js', source, pos(0, source.length));
  assert.deepEqual((await suggest(doc, { trigger: 'character', character: '.' })).map(item => item.label).sort(), ['enabled', 'name']);
  const line = source + 'name.toU';
  await suggest(edit('test.js', line, pos(0, line.length)));
  const request = await accept('toUpperCase');
  assert.equal(request.text, source + 'name.toUpperCase');
  h.result(request, undefined, false);
  await h.stop();
});

test('TypeScript rename stages in-memory and unopened file changes, preserving explicit property keys', async t => {
  const lib = 'export const value = 42;\n';
  const { root, h, edit } = await editor(t, write => write('lib.ts', lib));
  const doc = edit('main.ts', "import { value } from './lib';\nconst item = { value: value };");
  h.send({ type: 'language', feature: 'renameSymbol', path: doc.path, position: pos(1, 23), version: doc.version });
  const pick = await h.next('pick');
  assert.equal(pick.initialValue, 'value');
  h.result(pick, 'answer');
  const change = await h.next('workspaceEdit');
  const source = change.changes.find(item => item.path === doc.path);
  assert.equal(source.version, doc.version);
  assert.match(source.text, /const item = \{ value: answer \};/);
  const target = change.changes.find(item => item.path === join(root, 'lib.ts'));
  assert.equal(target.original, lib);
  assert.equal(target.text, 'export const answer = 42;\n');
  assert.equal(readFileSync(target.path, 'utf8'), lib);
  h.result(change);
  await h.stop();
});

test('TypeScript updates and clears diagnostics without executing source files or configured plugins', async t => {
  const trap = "require('node:fs').writeFileSync(__dirname + '/ran', 'yes');";
  const { root, h, edit } = await editor(t, write => {
    write('tsconfig.json', '{"compilerOptions": { "strict": true, "plugins": [{"name":"./plugin.js"}] }}');
    write('plugin.js', trap);
  });
  const doc = edit('check.ts', 'const broken: number = null;');
  const error = (await h.next('diagnostics')).items.find(item => item.path === doc.path);
  assert.equal(error.severity, 'error');
  assert.equal(error.source, 'ts');
  assert.match(error.message, /null.*number/);
  edit('check.ts', 'const broken: number = 42;');
  assert.deepEqual((await h.next('diagnostics')).items, []);
  edit('test.js', trap + '\nconst error = ;');
  assert.ok((await h.next('diagnostics')).items.some(item => item.path.endsWith('test.js')));
  assert.equal(existsSync(join(root, 'ran')), false);
  await h.stop();
});

test('TypeScript marks unused and deprecated code without reporting it as an error', async t => {
  const { h, edit } = await editor(t);
  const doc = edit('quiet.ts', "import { join } from 'node:path';\n/** @deprecated */\nfunction old() {}\nold();\nexport {};");
  const items = (await h.next('diagnostics')).items.filter(item => item.path === doc.path && item.tags?.length);
  assert.deepEqual(items.map(item => [item.line, item.severity, item.tags]).sort(), [[0, 'hint', [1]], [3, 'hint', [2]]]);
  edit('quiet.ts', 'const broken = ;');
  const next = (await h.next('diagnostics')).items;
  assert.ok(next.length && next.every(item => item.severity === 'error' && !item.tags?.length));
  await h.stop();
});

test('TSX project discovers unopened importers with root tsconfig paths and excludes ignored files', async t => {
  const { root, edit, ask, h } = await editor(t, write => {
    write('tsconfig.json', JSON.stringify({
      compilerOptions: { paths: { 'app/*': ['./*'] } },
      include: ['*.tsx'], exclude: ['ignored.tsx'],
    }));
    const source = "import { Title } from 'app/title';\nconst page = <Title />;";
    write('consumer.tsx', source);
    write('ignored.tsx', source);
    write('title.tsx', 'export function Old() {}');
  });
  edit('title.tsx', 'export function Title() { return <h1>Title</h1>; }');
  const refs = (await ask('references', pos(0, 17))).links;
  assert.ok(refs.some(r => r.targetUri === fileUri(join(root, 'consumer.tsx'))));
  assert.ok(!refs.some(r => r.targetUri.endsWith('ignored.tsx')));
  await h.stop();
});

test('TypeScript auto-import completion adds a sibling export in the same native edit', async t => {
  const { h, edit, suggest, accept } = await editor(t, write => {
    write('tsconfig.json', '{}');
    write('lib.ts', 'export const someExport = 42;');
  });
  const line = 'export const result = someExp';
  await suggest(edit('app.ts', line, pos(0, line.length)));
  const request = await accept('someExport');
  assert.match(request.text, /import \{ someExport \} from ["']\.\/lib["'];/);
  assert.ok(request.text.endsWith('export const result = someExport'));
  h.result(request, null, false);
  await h.stop();
});

test('TypeScript organize imports on save uses a versioned edit and no compiler side effects', async t => {
  const { h, edit } = await editor(t, (write, root) => {
    mkdirSync(join(root, '.vscode'));
    write('.vscode/settings.json', JSON.stringify({ 'editor.codeActionsOnSave': { 'source.organizeImports': 'explicit' } }));
    write('lib.ts', 'export const original = 42, extra = 21;');
  });
  const doc = edit('app.ts', "import { original, extra } from './lib';\nconsole.log(original);");
  h.send({ type: 'prepareSave', path: doc.path, version: doc.version, session: 12, reason: 'manual' });
  const action = await h.next('edit');
  assert.equal(action.saveSession, 12);
  assert.equal(action.version, doc.version);
  assert.doesNotMatch(action.text, /extra/);
  assert.match(action.text, /import .*original.* from /);
  h.send({ ...doc, version: 2, text: action.text });
  h.result(action);
  assert.deepEqual(await h.next('preparedSave'), { type: 'preparedSave', session: 12, version: 2, path: doc.path });
  assert.equal(existsSync(doc.path), false);
  await h.stop();
});

test('TypeScript quick fixes provide a plain text edit for a misspelled property', async t => {
  const { h, edit } = await editor(t);
  const doc = edit('app.ts', 'const data = { length: 3 };\ndata.lenght;');
  const marker = (await h.next('diagnostics')).items[0];
  assert.match(marker.message, /length/);
  h.send({ type: 'language', feature: 'codeAction', path: doc.path, position: pos(1, 7), version: doc.version });
  const picker = await h.next('pick');
  const fix = picker.items.find(item => item.label.includes('length'));
  assert.ok(fix);
  h.result(picker, fix.handle);
  const action = await h.next('edit');
  assert.equal(action.text, 'const data = { length: 3 };\ndata.length;');
  h.result(action);
  await h.stop();
});

function multiRoot(t, setup) {
  return editor(t, (write, root, p) => {
    const folders = [
      { name: 'App', path: root },
      { name: 'Library', path: join(p.dir, 'library') },
      { name: 'Nested', path: join(root, 'nested') },
    ];
    for (const folder of folders.slice(1)) mkdirSync(folder.path);
    p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders) };
    setup(write, root);
  });
}

test('TypeScript uses each folder’s paths, unsaved buffers and own rename targets', async t => {
  const { h, root, edit, ask } = await multiRoot(t, write => {
    for (const [prefix, module, value] of [['', 'app', '1'], ['../library/', 'lib', '"library"'], ['nested/', 'sub', 'true']]) {
      write(prefix + 'tsconfig.json', JSON.stringify({ compilerOptions: { paths: { model: ['./' + module] } } }));
      write(prefix + module + '.ts', 'export const value = ' + value + ';');
    }
  });
  const source = "import { value } from 'model';\nconsole.log(value);";
  const cursor = pos(1, 13);
  const def = async file => {
    const doc = edit(file, source);
    const target = (await ask('definition', cursor)).links[0];
    return { doc, path: target?.targetUri };
  };
  assert.equal((await def('main.ts')).path, fileUri(join(root, 'app.ts')));
  assert.equal((await def('../library/main.ts')).path, fileUri(join(root, '../library/lib.ts')));
  edit('nested/sub.ts', 'export const value = "unsaved";', undefined, false);
  const nested = await def('nested/main.ts');
  assert.equal(nested.path, fileUri(join(root, 'nested/sub.ts')));
  assert.match((await ask('hover', cursor)).markdown, /unsaved/);
  h.send({ type: 'language', feature: 'renameSymbol', path: nested.doc.path, position: cursor, version: nested.doc.version });
  h.result(await h.next('pick'), 'renamed');
  const change = await h.next('workspaceEdit');
  assert.deepEqual(change.changes.map(item => item.path).sort(), [nested.doc.path, join(root, 'nested/sub.ts')]);
  h.result(change);
  await h.stop();
});

test('TypeScript diagnostics follow the owning tsconfig and clear one project at a time', async t => {
  const { h, edit } = await multiRoot(t, write => {
    write('tsconfig.json', '{"compilerOptions":{"strict":true}}');
    write('nested/tsconfig.json', '{"compilerOptions":{"strict":false}}');
  });
  const errors = async () => (await h.next('diagnostics')).items.map(item => item.path).sort();
  const doc = edit('entry.ts', 'const same: number = null;');
  assert.deepEqual(await errors(), [doc.path]);
  const child = edit('nested/entry.ts', 'const same: number = null;');
  assert.deepEqual(await errors(), [doc.path]);
  edit('nested/entry.ts', 'const same: number = "broken";');
  assert.deepEqual(await errors(), [doc.path, child.path]);
  h.send({ type: 'close', path: child.path });
  assert.deepEqual(await errors(), [doc.path]);
  edit('entry.ts', 'const same: number = 42;');
  assert.deepEqual(await errors(), []);
  await h.stop();
});

test('outer TypeScript project cannot read a nested project through imports, symlinks or open documents', async t => {
  const { h, edit } = await multiRoot(t, (write, root) => {
    write('tsconfig.json', '{"include":["**/*.ts"]}');
    write('nested/lib.ts', 'export const secret = 123;');
    symlinkSync(join(root, 'nested'), join(root, 'linked'), 'junction');
  });
  edit('nested/lib.ts', 'export const secret = 42;');
  assert.deepEqual((await h.next('diagnostics')).items, []);
  const parent = edit('outer.ts', "import { secret } from './nested/lib';\nimport { secret as link } from './linked/lib';");
  const issues = (await h.next('diagnostics')).items.filter(item => item.severity === 'error');
  assert.equal(issues.length, 2);
  assert.ok(issues.every(item => item.path === parent.path && /Cannot find module/.test(item.message)));
  await h.stop();
});

test('changing a nested tsconfig reloads that folder without clearing diagnostics elsewhere', async t => {
  const { h, edit, write } = await multiRoot(t, write => {
    write('tsconfig.json', '{"compilerOptions":{"strict":true}}');
    write('nested/tsconfig.json', '{"compilerOptions":{"strict":false}}');
  });
  const errors = async () => (await h.next('diagnostics')).items.map(item => item.path).sort();
  const source = 'const value: number = null;';
  const main = edit('entry.ts', source);
  assert.deepEqual(await errors(), [main.path]);
  const nested = edit('nested/entry.ts', source);
  assert.deepEqual(await errors(), [main.path]);
  write('nested/tsconfig.json', '{"compilerOptions":{"strict":true}}');
  assert.deepEqual(await errors(), [main.path, nested.path]);
  await h.stop();
});

async function renameFiles(h, root, before, after, apply = true) {
  h.send({ type: 'prepareFileOperation', session: 73, operation: 'rename', path: join(root, before), newPath: join(root, after) });
  if (apply) {
    const request = await h.next('pick');
    assert.match(request.items[0].description, /TypeScript/);
    h.result(request, 1);
  }
  return (await h.next('fileOperationReady')).changes;
}

test('file rename updates open dirty imports and unopened reexports using the original UTF-16 positions', async t => {
  const source = "/* 😀 */ import { two } from './math';\r\nconsole.log(two);";
  const other = "export { two } from './math';\n";
  const { h, root, edit } = await editor(t, write => {
    write('math.ts', 'export const two = 2;');
    write('app.ts', '// saved text');
    write('index.ts', other);
    write('tsconfig.json', '{"include":["*.ts"]}');
  });
  const doc = edit('app.ts', source);
  await h.next('mode');
  const changes = await renameFiles(h, root, 'math.ts', 'numbers.ts');
  assert.deepEqual(changes.find(c => c.path === doc.path), {
    path: doc.path, version: doc.version, text: source.replace('./math', './numbers'),
    // The names share one letter.
    spans: [{ start: 32, end: 32, length: 2 }, { start: 33, end: 36, length: 4 }],
  });
  assert.deepEqual(changes.find(c => c.path === join(root, 'index.ts')), {
    path: join(root, 'index.ts'), original: other, text: other.replace('./math', './numbers'),
  });
  assert.equal(readFileSync(doc.path, 'utf8'), '// saved text');
  await h.stop();
});

test('unconfigured JS folder moves discover closed importers without editing build outputs', async t => {
  const { h, root, edit } = await editor(t, (write, root) => {
    mkdirSync(join(root, 'lib'));
    mkdirSync(join(root, 'dist'));
    write('lib/math.js', 'export const two = 2;');
    write('main.js', "import { two } from './lib/math.js';");
    write('dist/out.js', "import { two } from '../lib/math.js';");
  });
  edit('lib/math.js', 'export const two = 2;');
  await h.next('mode');
  const changes = await renameFiles(h, root, 'lib', 'utils');
  assert.equal(changes.length, 1);
  assert.equal(changes[0].path, join(root, 'main.js'));
  assert.equal(changes[0].text, "import { two } from './utils/math.js';");
  await h.stop();
});

test('file move respects the TypeScript never setting', async t => {
  const source = "import { two } from './math'; console.log(two);";
  const { h, root, edit } = await editor(t, (write, root) => {
    mkdirSync(join(root, '.vscode'));
    write('.vscode/settings.json', '{"typescript.updateImportsOnFileMove.enabled":"never"}');
    write('math.ts', 'export const two = 2;');
    write('app.ts', source);
  });
  edit('app.ts', source);
  await h.next('mode');
  assert.deepEqual(await renameFiles(h, root, 'math.ts', 'numbers.ts', false), []);
  await h.stop();
});

test('a JavaScript folder move honors the JavaScript opt-out', async t => {
  const source = "import { two } from './lib/math.js'; console.log(two);";
  const { h, root, edit } = await editor(t, (write, root) => {
    mkdirSync(join(root, '.vscode'));
    mkdirSync(join(root, 'lib'));
    write('.vscode/settings.json', '{"javascript.updateImportsOnFileMove.enabled":"never"}');
    write('lib/math.js', 'export const two = 2;');
    write('app.js', source);
  });
  edit('app.js', source);
  await h.next('mode');
  assert.deepEqual(await renameFiles(h, root, 'lib', 'utils', false), []);
  await h.stop();
});
