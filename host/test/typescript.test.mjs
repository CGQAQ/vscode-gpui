import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, renameSync, symlinkSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri } from './helpers.mjs';
import { editor, pos } from './typescript-editor.mjs';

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

test('TypeScript rename keeps the names of property keys and exports, or changes every file', async t => {
  const lib = 'export const value = 42;\n';
  const text = "import { value } from './lib';\nconst item = { value: value };";
  for (const aliases of [true, false]) {
    const { root, h, edit } = await editor(t, write => write('lib.ts', lib), { 'typescript.preferences.useAliasesForRenames': aliases });
    const doc = edit('main.ts', text);
    h.send({ type: 'language', feature: 'renameSymbol', path: doc.path, position: pos(1, 23), version: doc.version });
    const pick = await h.next('pick');
    assert.equal(pick.initialValue, 'value');
    h.result(pick, 'answer');
    if (aliases) {
      const change = await h.next('edit');
      assert.equal(change.text, "import { value as answer } from './lib';\nconst item = { value: answer };");
      h.result(change);
    } else {
      const change = await h.next('workspaceEdit');
      const source = change.changes.find(item => item.path === doc.path);
      assert.equal(source.version, doc.version);
      assert.equal(source.text, "import { answer } from './lib';\nconst item = { value: answer };");
      const target = change.changes.find(item => item.path === join(root, 'lib.ts'));
      assert.equal(target.original, lib);
      assert.equal(target.text, 'export const answer = 42;\n');
      assert.equal(readFileSync(target.path, 'utf8'), lib);
      h.result(change);
    }
    await h.stop();
  }
});

test('TypeScript updates and clears diagnostics without executing source files or configured plugins', async t => {
  const trap = "require('node:fs').writeFileSync(__dirname + '/ran', 'yes');";
  const { root, h, edit, problems } = await editor(t, write => {
    write('tsconfig.json', '{"compilerOptions": { "strict": true, "plugins": [{"name":"./plugin.js"}, {"name":"plugin"}] }}');
    write('plugin.js', trap);
    write('node_modules/plugin/index.js', trap);
  });
  const doc = edit('check.ts', 'export const broken: number = null;');
  const [error] = await problems(items => items.length);
  assert.equal(error.path, doc.path);
  assert.equal(error.severity, 'error');
  assert.equal(error.source, 'ts');
  assert.match(error.message, /null.*number/);
  edit('check.ts', 'export const broken: number = 42;');
  await problems(items => !items.length);
  edit('test.js', trap + '\nconst error = ;');
  await problems(items => items.some(item => item.path.endsWith('test.js') && item.severity === 'error'));
  assert.equal(existsSync(join(root, 'ran')) || existsSync(join(root, 'node_modules/plugin/ran')), false);
  await h.stop();
});

test('TypeScript marks unused and deprecated code without reporting it as an error', async t => {
  const { h, edit, problems } = await editor(t);
  edit('quiet.ts', "import { join } from 'node:path';\n/** @deprecated */\nfunction old() {}\nold();\nexport {};");
  const items = await problems(items => items.filter(item => item.tags?.length).length === 2);
  assert.deepEqual(items.filter(item => item.tags?.length).map(item => [item.line, item.severity, item.tags]).sort(),
    [[0, 'hint', [1]], [3, 'hint', [2]]]);
  edit('quiet.ts', 'const broken = ;');
  await problems(items => items.some(item => item.severity === 'error') && !items.some(item => item.tags?.includes(2)));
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

test('TypeScript auto-import completion adds the import of a sibling export', async t => {
  const { h, edit, suggest, accept } = await editor(t, write => {
    write('tsconfig.json', '{}');
    write('lib.ts', 'export const someExport = 42;');
  });
  const line = 'export const result = someExp';
  const doc = edit('app.ts', line, pos(0, line.length));
  // The exports of a new project are collected after the first question.
  let item;
  while (!item) item = (await suggest(doc)).find(item => item.label === 'someExport');
  // The list shows the details of the row before someone accepts it.
  h.send({ type: 'completionDetails', session: 0, id: item.id });
  assert.match((await h.next('completionDetails')).detail, /Add import from ".\/lib"/);
  const request = await accept('someExport');
  assert.equal(request.text, 'export const result = someExport');
  edit('app.ts', request.text, pos(0, request.text.length));
  h.result(request);
  const imported = await h.next('edit');
  assert.match(imported.text, /^import \{ someExport \} from ["']\.\/lib["'];\r?\n\r?\nexport const result = someExport$/);
  h.result(imported);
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
  assert.equal(readFileSync(doc.path, 'utf8'), '');
  await h.stop();
});

test('TypeScript quick fixes provide a plain text edit for a misspelled property', async t => {
  const { h, edit, problems } = await editor(t);
  const doc = edit('app.ts', 'const data = { length: 3 };\ndata.lenght;');
  await problems(items => items.some(item => /length/.test(item.message)));
  h.send({ type: 'language', feature: 'codeAction', path: doc.path, position: pos(1, 7), version: doc.version });
  const picker = await h.next('codeActionList');
  const index = picker.items.findIndex(item => item.label.includes('length'));
  assert.ok(index >= 0);
  h.result(picker, { index });
  const action = await h.next('edit');
  assert.equal(action.text, 'const data = { length: 3 };\ndata.length;');
  h.result(action);
  await h.stop();
});

function multiRoot(t, setup, settings) {
  return editor(t, (write, root, p) => {
    const folders = [
      { name: 'App', path: root },
      { name: 'Library', path: join(p.dir, 'library') },
      { name: 'Nested', path: join(root, 'nested') },
    ];
    for (const folder of folders.slice(1)) mkdirSync(folder.path);
    p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders) };
    setup(write, root);
  }, settings);
}

test('TypeScript uses each folder’s paths, unsaved buffers and own rename targets', async t => {
  const { h, root, edit, ask } = await multiRoot(t, write => {
    for (const [prefix, module, value] of [['', 'app', '1'], ['../library/', 'lib', '"library"'], ['nested/', 'sub', 'true']]) {
      write(prefix + 'tsconfig.json', JSON.stringify({ compilerOptions: { paths: { model: ['./' + module] } }, exclude: ['nested'] }));
      write(prefix + module + '.ts', 'export const value = ' + value + ';');
    }
  }, { 'js/ts.preferences.useAliasesForRenames': false });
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
  const { h, edit, close, problems } = await multiRoot(t, write => {
    write('tsconfig.json', '{"compilerOptions":{"strict":true}}');
    write('nested/tsconfig.json', '{"compilerOptions":{"strict":false}}');
  });
  const errors = (...paths) => problems(items =>
    JSON.stringify(items.filter(item => item.severity === 'error').map(item => item.path).sort()) === JSON.stringify(paths));
  const doc = edit('entry.ts', 'export const same: number = null;');
  await errors(doc.path);
  const child = edit('nested/entry.ts', 'export const same: number = null;');
  edit('nested/entry.ts', 'export const same: number = "broken";');
  await errors(doc.path, child.path);
  close(child);
  await errors(doc.path);
  edit('entry.ts', 'export const same: number = 42;');
  await errors();
  await h.stop();
});

test('changing a nested tsconfig reloads that folder without clearing diagnostics elsewhere', async t => {
  const { h, edit, write, problems } = await multiRoot(t, write => {
    write('tsconfig.json', '{"compilerOptions":{"strict":true}}');
    write('nested/tsconfig.json', '{"compilerOptions":{"strict":false}}');
  });
  const source = 'export const value: number = null;';
  const main = edit('entry.ts', source);
  await problems(items => items.length === 1 && items[0].path === main.path);
  const nested = edit('nested/entry.ts', source);
  write('nested/tsconfig.json', '{"compilerOptions":{"strict":true}}');
  const items = await problems(items => items.length === 2);
  assert.deepEqual(items.map(item => item.path).sort(), [main.path, nested.path]);
  await h.stop();
});

// Explorer moves the file first and then tells the extension.
async function move(h, root, before, after) {
  renameSync(join(root, before), join(root, after));
  h.send({ type: 'fileOperation', operation: 'rename', path: join(root, before), newPath: join(root, after) });
}
async function answer(h, label) {
  const question = await h.next('modalMessage');
  assert.deepEqual(question.buttons.map(item => item.label), ['No', 'Yes', 'Always', 'Never']);
  h.result(question, question.buttons.find(item => item.label === label).handle);
  return question.text;
}

test('a moved file asks before imports change in open and closed files', async t => {
  const source = "/* 😀 */ import { two } from './math';\r\nconsole.log(two);";
  const other = "export { two } from './math';\n";
  const { h, root, edit, ask } = await editor(t, write => {
    write('math.ts', 'export const two = 2;');
    write('app.ts', '// saved text');
    write('index.ts', other);
    write('tsconfig.json', '{"include":["*.ts"]}');
  });
  const doc = edit('app.ts', source);
  await ask('hover', pos(0, 21));
  await move(h, root, 'math.ts', 'numbers.ts');
  assert.match(await answer(h, 'Yes'), /Update imports for 'numbers.ts'\?/);
  const request = await h.next('workspaceEdit');
  const { changes } = request;
  assert.equal(changes.length, 2);
  assert.equal(changes.find(c => c.path === doc.path).text, source.replace('./math', './numbers'));
  assert.equal(changes.find(c => c.path === doc.path).version, doc.version);
  assert.deepEqual(changes.find(c => c.path === join(root, 'index.ts')), {
    path: join(root, 'index.ts'), original: other, text: other.replace('./math', './numbers'),
  });
  h.result(request);
  assert.equal(readFileSync(doc.path, 'utf8'), '// saved text');
  await h.stop();
});

test('a moved folder changes imports without a question if someone wants that', async t => {
  const { h, root, edit, ask } = await editor(t, write => {
    write('jsconfig.json', '{}');
    write('lib/math.js', 'export const two = 2;');
    write('main.js', "import { two } from './lib/math.js';\n");
  }, { 'javascript.updateImportsOnFileMove.enabled': 'always' });
  edit('main.js', "import { two } from './lib/math.js';\n");
  await ask('hover', pos(0, 10));
  await move(h, root, 'lib', 'utils');
  const request = await h.next('edit');
  assert.equal(request.path, join(root, 'main.js'));
  assert.equal(request.text, "import { two } from './utils/math.js';\n");
  h.result(request);
  await h.stop();
});

test('moves change nothing where each language says never', async t => {
  for (const [name, key] of [['math.ts', 'typescript'], ['math.js', 'javascript']]) {
    const source = "import { two } from './math'; console.log(two);";
    const app = name.replace('math', 'app');
    const { h, root, edit, ask } = await editor(t, write => {
      write(name, 'export const two = 2;');
      write(app, source);
    }, { [key + '.updateImportsOnFileMove.enabled']: 'never' });
    edit(app, source);
    await ask('hover', pos(0, 10));
    await move(h, root, name, 'moved' + name.slice(4));
    await ask('hover', pos(0, 10));
    await new Promise(resolve => setTimeout(resolve, 500));
    assert.deepEqual(h.pendingTypes().filter(type => ['modalMessage', 'edit', 'workspaceEdit'].includes(type)), []);
    await h.stop();
  }
});
