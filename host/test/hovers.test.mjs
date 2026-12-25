import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

async function setup(t, text, settings) {
  const p = project(t);
  if (settings) {
    mkdirSync(resolve(p.root, '.vscode'));
    writeFileSync(resolve(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, resolve('test/hovers-fixture'));
  const doc = {
    type: 'document', languageId: 'plaintext', path: p.path, version: 1, text, active: true, dirty: true,
  };
  h.send(doc);
  const ask = (feature, more) => h.send({ type: 'language', feature, path: p.path, version: 1, position: pos(0, 0), ...more });
  const run = (command, more) => ask('codeAction', { command, ...more });
  const choose = async (index, ok = true) => {
    const list = await h.next('codeActionList');
    h.result(list, { index }, ok);
    return list;
  };
  return { h, doc, ask, run, choose };
}

const values = hovers => hovers.map(hover => hover.contents.map(text => text.value));

test('a hover keeps its parts, and tells what each of them may do', async t => {
  const { h, ask } = await setup(t, 'trust\n');
  ask('hover', { id: 1 });
  const { hovers, markdown } = await h.next('lookup');
  // The newest provider comes first.
  const [second, first] = hovers;
  assert.deepEqual(first.contents, [
    { value: '[run](command:hovers.done)', commands: ['hovers.done'] },
    { value: 'all', commands: true }, { value: 'none', commands: false },
  ]);
  assert.deepEqual(first.range, { start: pos(0, 0), end: pos(0, 5) });
  assert.deepEqual(second.range, { start: pos(0, 1), end: pos(0, 2) });
  assert.match(markdown, /^second/);
  ask('hover', { id: 2, definition: true });
  assert.deepEqual(values((await h.next('lookup')).hovers)[0], ['Click to show 2 definitions\\.']);
  await h.stop();
});

test('quick answers do not wait for slow ones', async t => {
  const { h, ask } = await setup(t, 'slow\n');
  ask('hover', { id: 1 });
  const part = await h.next('hoverParts');
  assert.equal(part.id, 1);
  assert.deepEqual(values(part.hovers), [['second']]);
  h.command('hovers.finish');
  assert.deepEqual(values((await h.next('lookup')).hovers), [['second'], ['late']]);
  await h.stop();
});

test('extensions show more or less of a hover until it is released', async t => {
  const { h, ask } = await setup(t, 'abc\n');
  ask('hover', { id: 1 });
  let [, hover] = (await h.next('lookup')).hovers;
  const step = async delta => {
    const { key } = hover;
    h.send({ type: 'hoverVerbosity', key, delta });
    const next = await h.next('hoverChanged');
    assert.equal(next.key, key);
    hover = next.hover;
    return [hover.contents[0].value, hover.more, hover.less];
  };
  assert.deepEqual([hover.more, hover.less], [true, false]);
  assert.deepEqual(await step(1), ['level 1', true, true]);
  assert.deepEqual(await step(1), ['level 2', false, true]);
  assert.deepEqual(await step(-1), ['level 1', true, true]);
  h.send({ type: 'releaseHovers', id: 1 });
  h.send({ type: 'hoverVerbosity', key: hover.key, delta: 1 });
  h.command('hovers.finish.missing');
  await h.next('error');
  assert.equal(h.pendingTypes().includes('hoverChanged'), false);
  await h.stop(/.*hovers\.finish\.missing.*/g);
});

test('a definition shows without the indentation of its lines', async t => {
  const { h, ask } = await setup(t, 'abc\n  one {\n    two\n  }\n');
  ask('hover', { id: 1, definition: true });
  const [definition] = (await h.next('lookup')).hovers;
  assert.equal(definition.contents[0].value, '```plaintext\none {\n  two\n```');
  assert.deepEqual(definition.range, { start: pos(0, 0), end: pos(0, 3) });
  await h.stop();
});

test('a definition can be in a file that is not open', async t => {
  const { h, doc, ask } = await setup(t, 'other\n');
  writeFileSync(resolve(doc.path, '../other.cfg'), 'one\r\nfour = 4\r\n');
  ask('hover', { id: 1, definition: true });
  const [definition] = (await h.next('lookup')).hovers;
  assert.equal(definition.contents[0].value, '```cfg\nfour\n```');
  await h.stop();
});

test('problems tell their code, a page about it, and related places', async t => {
  const { h, doc } = await setup(t, 'abc\n  one\n');
  await h.next('editorFeatures'); // snippets
  await h.next('editorFeatures');
  h.command('hovers.problem');
  const { items: [problem, plain] } = await h.next('diagnostics');
  assert.deepEqual(problem.code, { value: 'E1', target: 'https://example.com/E1' });
  assert.deepEqual(problem.related.map(({ endLine, endCharacter, ...place }) => place),
    [{ path: doc.path, local: true, message: 'Declared here', line: 1, character: 2 }]);
  assert.deepEqual([plain.code, plain.related], [{ value: '7', target: 'command:hovers.done' }, undefined]);
  await h.stop();
});

test('conditions know what the active editor can do', async t => {
  const { h, doc } = await setup(t, 'abc\n');
  const snippets = { editorHasHoverProvider: false, editorHasCodeActionsProvider: true, supportedCodeAction: 'refactor.surround' };
  assert.deepEqual((await h.next('editorFeatures')).contexts, snippets);
  const { contexts } = await h.next('editorFeatures');
  assert.deepEqual(contexts, {
    editorHasHoverProvider: true, editorHasCodeActionsProvider: true, supportedCodeAction: 'quickfix refactor source other refactor.surround',
  });
  h.send({ ...doc, path: doc.path.replace('test.js', 'other.bin'), languageId: 'unknown' });
  assert.deepEqual((await h.next('editorFeatures')).contexts, snippets);
  await h.stop();
});

test('quick fixes are in groups, and disabled ones are not offered', async t => {
  const { h, run, choose } = await setup(t, 'mix\n');
  run('editor.action.quickFix');
  const { title, items, groups } = await choose(1);
  assert.equal(title, 'Quick Fix');
  assert.deepEqual(groups.map(group => [group.title, group.icon]), [
    ['Quick Fix', undefined], ['Extract', 'wrench'], ['Inline', 'wrench'], ['More Actions...', undefined],
  ]);
  assert.deepEqual(items.map(item => [item.group, item.label, item.kind, item.preview]), [
    [0, 'Fix it', 'quickfix', false], [1, 'Extract it', 'refactor.extract', true], [2, 'Inline it', 'refactor.inline', true],
    [3, 'Do more', 'other', false], [3, 'In a notebook', 'notebook', false],
  ]);
  assert.equal(await h.message(), 'Extract it');
  await h.stop();
});

test('a list has a page about its actions, and tells what they are for', async t => {
  const { h, run, choose } = await setup(t, 'help\n');
  const at = { line: 0, character: 0 }, end = { line: 0, character: 4 };
  run('editor.action.refactor');
  let list = await choose(undefined, false);
  // The page for the most specific kind counts.
  assert.deepEqual(list.documentation, [{ title: 'About refactoring' }]);
  assert.deepEqual(list.items.map(item => [item.label, item.disabled]), [['Turn it', undefined], ['Move it', 'Not now']]);
  run('editor.action.quickFix', { args: { lightbulb: true } });
  assert.deepEqual((await choose(undefined, false)).documentation, []);
  run('editor.action.quickFix');
  list = await h.next('codeActionList');
  // A disabled action is only there if someone asks for its kind.
  assert.deepEqual(list.items.map(item => [item.label, item.marks, item.problem]), [
    ['Mend it', [[at, end]], at], ['Turn it', [], undefined],
  ]);
  assert.equal(list.documentation[0].title, 'About fixes');
  h.result(list, { documentation: 0 });
  assert.equal(await h.message(), 'page');
  await h.stop();
});

test('each command asks for its kind of action', async t => {
  const { h, run, choose } = await setup(t, 'mix fix all none\n', { 'editor.codeActionWidget.showHeaders': false });
  const text = async () => (await h.next('message')).text;
  run('editor.action.refactor');
  const list = await choose(undefined, false);
  assert.deepEqual(list.items.map(item => [item.group, item.label]), [[undefined, 'Inline it'], [undefined, 'Extract it'], [undefined, 'Select a symbol first']]);
  run('editor.action.refactor', { args: { kind: 'refactor.move' } });
  assert.deepEqual((await choose(undefined, false)).items.map(item => item.disabled), ['Select a symbol first']);
  run('editor.action.refactor', { args: { kind: 'refactor.move', apply: 'first' } });
  assert.equal(await text(), 'Select a symbol first');
  run('editor.action.refactor', { args: { kind: 'refactor.inline', apply: 'ifSingle' } });
  assert.equal(await h.message(), 'Inline it');
  run('editor.action.organizeImports');
  assert.equal(await h.message(), 'Sort imports');
  run('editor.action.sourceAction');
  assert.deepEqual((await choose(undefined, false)).items.map(item => item.label), ['Sort imports']);
  const at = character => ({ position: pos(0, character) });
  run('editor.action.autoFix', at(4));
  assert.equal(await h.message(), 'Best fix');
  run('editor.action.fixAll', at(8));
  assert.equal(await h.message(), 'Repair everything');
  run('editor.action.codeAction', { ...at(4), args: { kind: 'quickfix', apply: 'first', preferred: true } });
  assert.equal(await h.message(), 'Best fix');
  const none = {
    'editor.action.quickFix': 'No code actions available', 'editor.action.refactor': 'No refactorings available',
    'editor.action.sourceAction': 'No source actions available', 'editor.action.autoFix': 'No auto fixes available',
    'editor.action.organizeImports': 'No organize imports action available',
    'editor.action.fixAll': 'No fix all action available',
  };
  for (const [id, message] of Object.entries(none)) {
    run(id, at(13));
    assert.equal(await text(), message);
  }
  await h.stop();
});

test('a quick fix can be for another problem of the line', async t => {
  const { h, run, choose } = await setup(t, 'none fix\n');
  run('editor.action.quickFix', { nearby: [pos(0, 6)] });
  assert.deepEqual((await choose(undefined, false)).items.map(item => item.label), ['Best fix', 'Later fix']);
  await h.stop();
  const off = await setup(t, 'none fix\n', { 'editor.codeActionWidget.includeNearbyQuickFixes': false });
  off.run('editor.action.quickFix', { nearby: [pos(0, 6)] });
  assert.equal((await off.h.next('message')).text, 'No code actions available');
  await off.h.stop();
});

test('the lightbulb knows whether there is something to do', async t => {
  const { h, doc } = await setup(t, 'mix fix none\n');
  const count = async (character, purpose = 'lightbulb') => {
    const at = pos(0, character);
    h.send({ type: 'codeActions', purpose, session: character, path: doc.path, version: 1, start: at, end: at });
    const reply = await h.next('codeActions');
    assert.deepEqual([reply.purpose, reply.session, reply.path, reply.version], [purpose, character, doc.path, 1]);
    return [reply.count, reply.preferred];
  };
  assert.deepEqual(await count(1), [4, false]);
  assert.deepEqual(await count(5), [2, true]);
  assert.deepEqual(await count(9), [0, false]);
  assert.deepEqual(await count(2, 'hover'), [1, false]);
  await h.stop();
});
