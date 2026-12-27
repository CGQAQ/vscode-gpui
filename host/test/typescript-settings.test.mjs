import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { editor, pos } from './typescript-editor.mjs';

const caret = (text, mark = text.includes('¦') ? '¦' : '|') => {
  const before = text.slice(0, text.indexOf(mark)).split('\n');
  return [text.replace(mark, ''), pos(before.length - 1, before.at(-1).length)];
};
const start = async (t, settings, setup) => {
  const all = await editor(t, setup, settings);
  const { h, edit, suggest, ask, accept } = all;
  // Opens a file with its cursor at the mark.
  const open = (name, text) => edit(name, ...caret(text));
  return {
    ...all, open,
    async labels(name, text) {
      const doc = open(name, text);
      return (await suggest(doc)).map(item => item.label);
    },
    // What is in the file after someone accepted an entry.
    async insert(name, text, label) {
      const doc = open(name, text);
      const items = await suggest(doc);
      assert.ok(items.some(item => item.label === label), items.map(item => item.label).join());
      const request = await accept(label);
      h.result(request, null, false);
      return request;
    },
    // What an entry puts in, also if it would fit only loosely.
    async entry(text, label) {
      const { path, version, activePosition: position } = open('app.ts', text);
      h.send({ type: 'complete', session: 1, path, version, position, anchor: position });
      return (await h.next('completions')).items.find(item => item.label === label)?.insert;
    },
    // Resolves when the language has all its services.
    ready: async (name = 'app.ts') => { open(name, '|let ready;'); await ask('hover', pos(0, 5)); },
  };
};
const comment = '/** |*/\nfunction sum(a: number, b: number) { return a + b; }';
const code = `/** Adds two numbers. */
export function add(left: number, right = 1) { return left + right; }
`;

test('completions of JavaScript and TypeScript have paths, comments, calls, members and imports', async t => {
  const { h, labels, insert, entry, ready } = await start(t, {}, write => {
    write('tsconfig.json', '{"compilerOptions":{"strict":true,"module":"esnext","moduleResolution":"bundler"}}');
    write('lib.ts', code);
  });
  await ready();
  assert.deepEqual(await labels('app.ts', "import { add } from './li|';"), ['lib']);
  assert.equal(await entry(comment, '/** */'), '/**\n * $0\n * @param a ${1}\n * @param b ${2}\n * @returns ${3}\n */');
  // Only the name, unless a setting asks for the whole call.
  assert.equal((await insert('app.ts', "import { add } from './lib';\nad|", 'add')).text, "import { add } from './lib';\nadd");
  assert.equal(await entry('declare const user: { name: string } | undefined;\nuser.na¦', 'name'), '?.name');
  assert.match((await insert('app.ts', 'interface Shape { area(scale: number): number }\nclass Box implements Shape {\n  are|\n}', 'area')).text,
    /area\(scale: number\): number \{\s+\}/);
  assert.match((await insert('app.ts', 'const shape: { area(scale: number): number } = {\n  are|\n};', 'area')).text, /area/);
  assert.equal((await insert('app.ts', 'import { ad|', 'add')).text, 'import { add } from "./lib";');
  await h.stop();
});

test('settings for suggestions change completions, also for one language', async t => {
  const { h, labels, insert, entry, ready } = await start(t, {
    'js/ts.suggest.completeFunctionCalls': true, 'typescript.suggest.paths': false, 'js/ts.suggest.autoImports': false,
    'js/ts.suggest.jsdoc.enabled': false, '[javascript]': { 'js/ts.suggest.enabled': false },
  }, write => {
    write('tsconfig.json', '{"compilerOptions":{"allowJs":true}}');
    write('lib.ts', code);
  });
  await ready();
  const call = await insert('app.ts', 'declare function add(left: number, right?: number): number;\nad|', 'add');
  assert.equal(call.text, 'declare function add(left: number, right?: number): number;\nadd(left)');
  assert.deepEqual(call.tabstops.map(stop => stop.index), [1, 2, 0]);
  assert.deepEqual(await labels('app.ts', "import { add } from './li|';"), []);
  assert.ok(!(await labels('app.ts', 'const own = 1;\nad|')).includes('add'));
  assert.equal(await entry(comment, '/** */'), undefined);
  // Words of the file stay.
  assert.ok(!(await labels('app.js', 'const data = {};\ndata.toStr|')).includes('toString'));
  await h.stop();
});

test('imports are written with the wanted quotes, paths and endings', async t => {
  const config = '{"compilerOptions":{"strict":true,"module":"esnext","moduleResolution":"bundler","paths":{"@/*":["./src/*"]}}}';
  const setup = write => {
    write('tsconfig.json', config);
    write('src/lib/math.ts', code + 'export interface Point { x: number }\n');
    write('src/lib/private.ts', 'export const hidden = 1;\n');
  };
  for (const [settings, expected] of [
    [{}, 'import { add } from "@/lib/math";'],
    [{ 'js/ts.preferences.quoteStyle': 'single', 'js/ts.preferences.importModuleSpecifier': 'relative' }, "import { add } from '../lib/math';"],
    [{ 'js/ts.preferences.quoteStyle': 'double', '[typescript]': { 'js/ts.preferences.quoteStyle': 'single' } }, "import { add } from '@/lib/math';"],
    [{ 'typescript.preferences.quoteStyle': 'single', 'typescript.preferences.importModuleSpecifier': 'relative',
      'typescript.preferences.importModuleSpecifierEnding': 'js', 'js/ts.preferences.autoImportFileExcludePatterns': ['**/private.ts'],
      'js/ts.preferences.preferTypeOnlyAutoImports': true }, "import { add } from '../lib/math.js';"],
  ]) {
    const { h, open, problems } = await start(t, settings, setup);
    const fix = async (text, name, label) => {
      const doc = open('src/app/main.ts', text);
      await problems(items => items.some(item => item.message.startsWith(`Cannot find name '${name}'`)));
      h.send({ type: 'language', feature: 'codeAction', path: doc.path, position: doc.activePosition, version: doc.version });
      const pick = await h.next('codeActionList');
      const index = pick.items.findIndex(item => item.label.startsWith(label));
      h.result(pick, { index }, index >= 0);
      if (index < 0) return pick.items.map(item => item.label);
      const change = await h.next('edit');
      h.result(change);
      return change.text.split(/\r?\n/)[0];
    };
    assert.equal(await fix('ad|d(1);\nexport {};', 'add', 'Add import'), expected);
    if (settings['typescript.preferences.quoteStyle']) {
      assert.equal(await fix('export const point: Poi|nt = { x: 1 };', 'Point', 'Add import'), "import type { Point } from '../lib/math.js';");
    }
    await h.stop();
  }
});

test('formatting follows its settings and can be off for one language', async t => {
  const { h, open, ready } = await start(t, {
    'js/ts.format.semicolons': 'insert', 'js/ts.format.placeOpenBraceOnNewLineForFunctions': true,
    'typescript.format.insertSpaceBeforeFunctionParenthesis': true, 'javascript.format.enable': false,
  });
  await ready();
  const doc = open('app.ts', '|function one(){\nreturn 1}\nconst two=[ 1,2 ]\n');
  h.send({ type: 'format', path: doc.path });
  const change = await h.next('edit');
  assert.equal(change.text, 'function one ()\n{\n    return 1;\n}\nconst two = [1, 2];\n');
  h.result(change);
  const script = open('app.js', '|function one(){return 1}\n');
  h.send({ type: 'format', path: script.path });
  assert.equal((await h.next('modalMessage')).text, "There is no formatter for 'javascript' files installed.");
  await h.stop();
});

test('inlay hints and lenses for references and implementations appear when they are on', async t => {
  const text = `interface Shape { area(): number }
class Box implements Shape { area() { return add(2, 3); } }
enum Size { Small, Large }
function add(left: number, right: number) { return left + right; }
const total = add(1, 2);
export { Box, Size, total };|`;
  const plain = await start(t, {}, write => write('tsconfig.json', '{}'));
  await plain.ready();
  plain.open('app.ts', text);
  assert.deepEqual((await plain.features('inlayHints', pos(5, 0))).items, []);
  assert.deepEqual((await plain.features('codeLenses')).items, []);
  await plain.h.stop();

  const { h, open, features, ready } = await start(t, {
    'js/ts.inlayHints.parameterNames.enabled': 'all', 'js/ts.inlayHints.variableTypes.enabled': true,
    'typescript.inlayHints.functionLikeReturnTypes.enabled': true, 'js/ts.inlayHints.enumMemberValues.enabled': true,
    'js/ts.referencesCodeLens.enabled': true, 'js/ts.referencesCodeLens.showOnAllFunctions': true,
    'js/ts.implementationsCodeLens.enabled': true,
  }, write => write('tsconfig.json', '{}'));
  await ready();
  open('app.ts', text);
  const hints = (await features('inlayHints', pos(5, 0))).items.map(item => [item.position.line, item.label.trim()]);
  assert.deepEqual(hints, [[1, ': number'], [1, 'left:'], [1, 'right:'], [2, '= 0'], [2, '= 1'], [3, ': number'],
    [4, ': number'], [4, 'left:'], [4, 'right:']]);
  const lenses = (await features('codeLenses')).items.map(item => item.line + ' ' + item.title).sort();
  assert.deepEqual(lenses, ['0 1 implementation', '0 1 reference', '0 1 reference', '1 1 reference', '1 1 reference',
    '2 0 references', '2 0 references', '2 1 reference', '3 2 references']);
  await h.stop();
});

test('checks can be off, and warnings about style can be errors', async t => {
  const bad = "const text: string = 1;\nfunction one(a: number) { switch (a) { case 1: a++; case 2: } }\none(1); |";
  const config = write => write('tsconfig.json', '{"compilerOptions":{"noFallthroughCasesInSwitch":true}}');
  const seen = async (settings, matches) => {
    const { h, open, problems, ready } = await start(t, settings, config);
    await ready();
    open('app.ts', bad);
    const items = matches && await problems(matches);
    open('syntax.ts', 'const = ;|');
    if (!matches) {
      open('plain.ts', '|');
      await new Promise(resolve => setTimeout(resolve, 1500));
      while (h.pendingTypes().includes('diagnostics')) assert.deepEqual((await h.next('diagnostics')).items, []);
    }
    await h.stop();
    return items?.map(item => item.line + ' ' + item.severity).sort();
  };
  const two = items => items.filter(item => item.severity !== 'hint').length === 2;
  assert.deepEqual(await seen({}, two), ['0 error', '1 warn']);
  assert.deepEqual(await seen({ 'js/ts.reportStyleChecksAsWarnings': false }, two), ['0 error', '1 error']);
  await seen({ 'typescript.validate.enable': false });
  await seen({ 'js/ts.validate.enabled': false });
});

test('the editor gets colors, folds, symbols, selections, occurrences and targets', async t => {
  const { h, open, features, ask, ready } = await start(t, {}, write => write('tsconfig.json', '{}'));
  await ready();
  const text = `interface Shape {
  area(): number;
}
class Box implements Shape {
  area() { return 1; }
}
const box = new B|ox();
box.area();
`;
  const doc = open('app.ts', text);
  assert.ok((await features('semanticTokens', pos(8, 0))).data.length);
  assert.deepEqual((await features('foldingRanges')).items.map(item => [item.start, item.end]), [[0, 2], [3, 5]]);
  assert.deepEqual((await features('documentSymbols')).items.map(item => item.name), ['Shape', 'area', 'Box', 'area', 'box']);
  assert.ok((await features('selectionRanges')).items.length > 2);
  assert.equal((await features('documentHighlights')).items.length, 2);
  const line = async feature => (await ask(feature, feature === 'implementation' ? pos(0, 11) : pos(6, 7))).links.map(link => link.targetRange.start.line);
  assert.deepEqual(await line('typeDefinition'), [3]);
  assert.deepEqual(await line('implementation'), [3]);
  h.send({ type: 'workspaceSymbols', session: 1, query: 'Shape' });
  assert.ok((await h.next('workspaceSymbols')).items.some(item => item.name === 'Shape'));
  h.command('editor.showCallHierarchy');
  assert.equal((await h.next('hierarchy')).calls, true);
  assert.equal(readFileSync(doc.path, 'utf8'), '');
  await h.stop();
});

test('pasted code brings its imports unless that is off', async t => {
  for (const settings of [{}, { 'js/ts.updateImportsOnPaste.enabled': false }]) {
    const { h, edit, ready } = await start(t, settings, write => {
      write('tsconfig.json', '{}');
      write('lib.ts', code);
    });
    await ready('main.ts');
    const text = 'export const total = add(1);';
    const source = edit('app.ts', "import { add } from './lib';\n" + text, pos(1, 28), true, pos(1, 0));
    h.send({ ...source, type: 'prepareCopy', text, copyId: 'one' });
    const target = edit('main.ts', '', pos(0, 0));
    h.send({ ...target, type: 'automaticPaste', text, copyId: 'one', preferences: ['text.updateImports'] });
    if (settings['js/ts.updateImportsOnPaste.enabled'] === false) await h.next('defaultPaste');
    else {
      const change = await h.next('edit');
      assert.match(change.text, /^import \{ add \} from ["']\.\/lib["'];\s+export const total = add\(1\);/);
      h.result(change);
    }
    await h.stop();
  }
});

test('imports are organized, sorted or only cleaned on save, in the wanted order', async t => {
  const text = "import { b, A, a } from './two';\nimport { one } from './one';\nconsole.log(one, b, A);";
  for (const [kind, expected] of [
    ['source.organizeImports', "import { one } from './one';\nimport { A, b } from './two';\nconsole.log(one, b, A);"],
    ['source.sortImports', "import { one } from './one';\nimport { A, a, b } from './two';\nconsole.log(one, b, A);"],
    ['source.removeUnusedImports', "import { b, A } from './two';\nimport { one } from './one';\nconsole.log(one, b, A);"],
  ]) {
    const { h, edit, ready } = await start(t, {
      'editor.codeActionsOnSave': { [kind]: 'explicit' },
      'js/ts.preferences.organizeImports': { caseSensitivity: 'caseSensitive', unicodeCollation: 'ordinal' },
    }, write => {
      write('tsconfig.json', '{}');
      write('one.ts', 'export const one = 1;');
      write('two.ts', 'export const a = 1, b = 2, A = 3;');
    });
    await ready();
    const doc = edit('app.ts', text);
    h.send({ type: 'prepareSave', path: doc.path, version: doc.version, session: 1, reason: 'manual' });
    const change = await h.next('edit');
    assert.equal(change.text.replaceAll('\r', ''), expected);
    h.send({ ...doc, version: doc.version + 1, text: change.text });
    h.result(change);
    await h.next('preparedSave');
    await h.stop();
  }
});
