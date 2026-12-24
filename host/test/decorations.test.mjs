import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

const SOURCE = '😀ab\r\nb\r\nc';

async function fixture(t, name = 'decorations-fixture', text = SOURCE) {
  const p = project(t);
  const h = await launch(t, p, resolve(`test/${name}`));
  const doc = {
    type: 'document', languageId: 'javascript', path: p.path, version: 3, text, active: true, dirty: true,
  };
  h.send(doc);
  const next = async () => (await h.next('decorations')).update;
  return { h, doc, next };
}

async function marked(t) {
  const { h, doc, next } = await fixture(t);
  const run = action => h.send({ type: 'command', id: 'decorations.test', args: [action] });
  run('line');
  const line = await next();
  const emphasis = await next();
  return { h, doc, run, next, line, emphasis };
}

test('styles are registered once and only what can be drawn crosses the bridge', async t => {
  const { h, doc, run, next, line, emphasis } = await marked(t);
  const { key, ...looks } = line;
  const note = { before: { text: 'note' } };
  assert.deepEqual(looks, {
    kind: 'register', whole: true, behavior: 0, lane: 2,
    dark: { background: '#1e784033', overview: '#33aabbff', ...note },
    light: { background: 'diffEditor.insertedLineBackground', overview: '#33aabbff', ...note },
  });
  assert.equal(emphasis.kind, 'register');
  assert.deepEqual(emphasis.dark, { color: '#ff0000ff', weight: 700, line: { under: true, wavy: true } });
  assert.equal(emphasis.light.color, '#123456ff');
  assert.notEqual(emphasis.key, line.key);
  const base = { kind: 'set', path: doc.path, version: 3 };
  assert.deepEqual(await next(), { ...base, key: line.key, ranges: [[1, 0, 1, 0], [2, 0, 2, 1]] });
  run('rich');
  const rich = await next();
  const after = text => ({ after: { margin: [0, 0, 0, '2em'], text } });
  assert.deepEqual(rich, { ...base, key: emphasis.key, ranges: [[0, 2, 0, 4]],
    looks: [{ dark: after('two'), light: after('light') }], own: [[0, 0]],
    hovers: [[{ value: 'who changed it', commands: false }]], said: [[0, 0]] });
  assert.doesNotMatch(JSON.stringify([line, emphasis, rich]), /invalid\.example|unsupported/);
  run('replace');
  assert.deepEqual(await next(), { ...base, key: emphasis.key, ranges: [[2, 0, 2, 1]] });
  run('empty');
  assert.deepEqual(await next(), { ...base, key: emphasis.key, ranges: [] });
  run('dispose');
  assert.deepEqual(await next(), { kind: 'dispose', key: line.key });
  await h.stop();
});

test('switching editors and closing files clear marks while preserving registered styles', async t => {
  const { h, doc, run, next, line } = await marked(t);
  assert.equal((await next()).key, line.key);
  const other = { ...doc, version: 6, path: doc.path + '.other' };
  h.send(other);
  assert.deepEqual(await next(), { kind: 'clear', path: doc.path });
  run('line');
  assert.deepEqual(await next(), {
    kind: 'set', key: line.key, path: other.path, version: other.version,
    ranges: [[1, 0, 1, 0], [2, 0, 2, 1]],
  });
  h.send({ type: 'close', path: other.path });
  assert.deepEqual(await next(), { kind: 'clear', path: other.path });
  await h.stop();
});

test('marks from the document change listener target the updated editor version', async t => {
  const { h, doc, run, next, line } = await marked(t);
  assert.equal((await next()).version, 3);
  run('listen');
  assert.equal(await h.message(), true);
  h.send({ ...doc, version: 4, text: 'new prefix ' + doc.text });
  assert.deepEqual(await next(), {
    kind: 'set', key: line.key, path: doc.path, version: 4, ranges: [[0, 0, 0, 0]],
  });
  await h.stop();
});

test('every option of a decoration is read as CSS, for both kinds of themes', async t => {
  const text = 'letters struck box frame spread whole note pill swatch picture gutter dot themed own other closed';
  const { h, next } = await fixture(t, 'decoration-looks-fixture', text);
  const look = async name => {
    h.send({ type: 'command', id: 'looks.show', args: [name] });
    const [style, set] = [await next(), await next()];
    assert.deepEqual([style.kind, set.kind, set.key], ['register', 'set', style.key]);
    return { ...style, set };
  };
  const dark = async name => (await look(name)).dark;
  assert.deepEqual(await dark('letters'), {
    slant: 'italic', weight: 700, color: '#ff7b72ff', line: { under: true, wavy: true, color: '#56d364ff' },
  });
  assert.deepEqual(await dark('struck'), { opacity: 0.5, line: { through: true } });
  assert.deepEqual(await dark('box'), {
    background: '#264f78ff', radius: [4, 4, 4, 4], border: { width: [2, 2, 2, 2], color: '#ffa657ff' },
  });
  assert.deepEqual(await dark('frame'), {
    cursor: 'pointer', outline: { width: 1, color: 'editorWarning.foreground', dashed: true },
  });
  assert.deepEqual(await dark('spread'), { background: '#ffffff22', spacing: 6 });
  const whole = await look('whole');
  assert.deepEqual([whole.whole, whole.lane, whole.behavior], [true, 7, 0]);
  assert.deepEqual(whole.light, {
    background: '#23863655', border: { width: [0, 0, 2, 0], color: '#3fb950ff' }, overview: '#3fb950ff',
  });
  assert.deepEqual(await dark('note'), { after: {
    slant: 'italic', color: 'editorCodeLens.foreground', margin: [0, 0, 0, '3em'], text: ' who changed it',
  } });
  // Extensions put more CSS behind a semicolon.
  assert.deepEqual(await dark('pill'), { after: {
    color: '#ffffffff', background: '#1f6febff', margin: [0, '1ch', 0, '1ch'], padding: [0, 5, 0, 5],
    radius: [4, 4, 4, 4], border: { width: [1, 1, 1, 1], color: '#79c0ffff' }, size: '0.8em', text: 'NEW',
  } });
  assert.deepEqual(await dark('swatch'), { before: {
    background: '#d2a8ffff', width: 12, height: 12, margin: [0, 28, 0, 0], text: '',
  } });
  const { before } = await dark('picture');
  assert.match(before.icon, /decoration-looks-fixture[\\/]icon\.svg$/);
  const { gutter } = await dark('gutter');
  assert.deepEqual([gutter.picture, gutter.size], [before.icon, ['contain']]);
  const dot = await dark('dot');
  assert.match(dot.gutter.picture, /dark\.png$/);
  assert.deepEqual(dot.gutter.size, ['60%']);
  const themed = await look('themed');
  assert.deepEqual([themed.dark, themed.light].map(({ background, after }) => [background, after.text, after.color]), [
    ['#5a32a3ff', 'dark', '#888888ff'], ['#ffd33dff', 'light', '#888888ff'],
  ]);
  const { set } = await look('own');
  assert.deepEqual(set.own, [[0, 0], [1, 1]]);
  assert.deepEqual(set.looks.map(({ dark }) => dark.after), [
    { color: '#79c0ffff', text: ' first' }, { color: '#ffa657ff', text: ' second' },
  ]);
  assert.equal((await look('closed')).behavior, 1);
  await h.stop();
});

test('hovers over ranges carry icons, sizes of pictures and the folder of their links', async t => {
  const { h, next } = await fixture(t, 'decoration-looks-fixture', 'some words');
  h.send({ type: 'command', id: 'looks.say' });
  await next();
  const { hovers, said } = await next();
  assert.deepEqual(said, [[0, 0], [1, 1], [2, 0]]);
  const [plain, [rich, second]] = hovers;
  assert.deepEqual(plain, [{ value: 'plain $(edit)', commands: false }]);
  assert.equal(rich.value, '![](icon:edit/ea73) [![](icon:edit/ea73/link) all](command:looks.show) '
    + '<img src="a.png" alt="face" width="32" height="16"> `$(edit)` |&nbsp;$\\(edit\\)');
  assert.deepEqual(rich.commands, ['looks.show']);
  assert.match(rich.base, /^file:\/\/\/.*decoration-looks-fixture\/?$/);
  assert.deepEqual(second, { value: '*two*', commands: false });
  await h.stop();
});

test('the modified side of a comparison can be decorated', async t => {
  const { h, doc, next } = await fixture(t, 'decoration-looks-fixture', 'some words');
  const original = 'memo:/a', modified = pathToFileURL(doc.path + '.new').href;
  const show = async version => {
    const text = 'a box\n' + version;
    const tab = { id: 'review', kind: 'diff', title: 'Review', original, modified, diffVersion: version };
    h.send({ type: 'diffDocument', tabId: tab.id, original, modified, version, before: 'box', text });
    h.send({ type: 'tabs', active: 0, tabs: [tab], groups: [{ id: 1, active: 0, indices: [0] }] });
    // The comparison becomes an editor of extensions a moment later.
    for (let tries = 0; tries < 50; tries++) {
      h.command('looks.texts');
      if ((await h.message())[0] === text) break;
    }
    h.command('looks.everywhere');
  };
  await show(7);
  const { key } = await next();
  const box = { kind: 'set', path: modified, tabId: 'review', compared: 7, key, version: 7, ranges: [[0, 2, 0, 5]] };
  assert.deepEqual(await next(), box);
  await show(8);
  assert.deepEqual(await next(), { ...box, compared: 8, version: 8 });
  h.send({ type: 'tabs', active: -1, tabs: [], groups: [{ id: 1, active: -1, indices: [] }] });
  assert.deepEqual(await next(), { kind: 'clear', path: modified, tabId: 'review', compared: 8 });
  await h.stop();
});
