import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/every-menu-fixture');

/** The menus of rows as the window knows them, until a place has its own. */
function follow(h) {
  const places = {};
  return async place => {
    while (!places[place]) {
      const event = await h.next('rowMenus');
      places[event.place] = event.menus;
    }
    return places[place].map(items => items.map(item => item.title));
  };
}

test('every menu has its entry, and commands get what those of VS Code get', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const shown = follow(h);
  const run = async (place, target = {}) => {
    h.send({ type: 'rowCommand', place, command: 'every.' + place, target });
    return h.message();
  };

  // Places without arguments.
  for (const place of ['titleBar', 'issue/reporter', 'viewContainer/title', 'mergeEditor/result/title',
    'editor/inlineCompletions/actions', 'scm/repositories/title']) {
    assert.deepEqual(await shown(place), [[place]]);
    assert.deepEqual(await run(place), [place]);
  }

  // Explorer hands over the row and all that are selected.
  const rows = ['a.js', 'b.js'].map(name => join(p.root, name));
  h.send({ type: 'command', id: 'every.explorer/context', args: [], resource: rows[0], resources: rows });
  assert.deepEqual(await h.message(), ['explorer/context', 'file:a.js', ['file:a.js', 'file:b.js']]);

  // The Graph and the list of repositories.
  const git = { id: 'git', label: 'Git', rootUri: 'file:project' };
  const root = p.root;
  const item = { id: 'abc', parentIds: ['def'], subject: 'One', message: 'One\n\nMore', author: 'Test', references: [
    { id: 'refs/heads/main', name: 'main', category: 'branches' }, { id: 'refs/tags/v1', name: 'v1', category: 'tags' }] };
  const commit = { ...item, references: [
    { ...item.references[0], icon: { id: 'git-branch' } }, { ...item.references[1], icon: { id: 'tag' } }] };
  assert.deepEqual(await shown('scm/history/title'), [['scm/history/title']]);
  assert.deepEqual(await run('scm/history/title', { root }), ['scm/history/title', git]);
  assert.equal((await shown('scm/historyItem/context')).length, 2);
  assert.deepEqual(await run('scm/historyItem/context', { root, item }), ['scm/historyItem/context', git, commit]);
  // The menu of a commit has one for each name with the entries for names.
  h.send({ type: 'rowMenu', id: 7, place: 'scm/historyItem/context', target: { root, item } });
  const { items } = await h.next('rowMenu');
  const names = items.find(entry => entry.title === 'scm/historyItemRef/context').children;
  assert.deepEqual(names.map(entry => entry.title), ['main', 'v1']);
  h.send({ type: 'rowCommand', place: 'scm/historyItem/context', command: names[1].id, target: { root, item } });
  assert.deepEqual(await h.message(), ['scm/historyItemRef/context', git, commit, 'refs/tags/v1']);
  assert.equal((await shown('scm/artifactGroup/context')).length, 4);
  assert.deepEqual(await run('scm/artifactGroup/context', { root, group: 'tags' }),
    ['scm/artifactGroup/context', git, { id: 'tags', name: 'Tags', icon: { id: 'tag' }, supportsFolders: true }]);
  assert.equal((await shown('scm/artifact/context')).length, 8);
  assert.deepEqual(await run('scm/artifact/context', { root, group: 'branches', item: { id: 'refs/heads/main', name: 'main', icon: 'git-branch' } }),
    ['scm/artifact/context', git, { id: 'refs/heads/main', name: 'main', icon: { id: 'git-branch' } }]);

  // The field for a message. Its action runs until the command ends.
  assert.deepEqual(await shown('scm/inputBox'), [['scm/inputBox']]);
  const files = [['a.js'], ['b.js', 'c.js'], [], ['d.js']].map(names => names.map(name => join(root, name)));
  h.send({ type: 'messageAction', command: 'every.scm/inputBox', target: { root, files } });
  const [place, folder, groups, token] = await h.message();
  assert.deepEqual([place, folder], ['scm/inputBox', 'file:project']);
  assert.deepEqual(groups, [
    { resourceGroupId: 'merge', resources: [] }, { resourceGroupId: 'index', resources: ['file:a.js'] },
    { resourceGroupId: 'workingTree', resources: ['file:b.js', 'file:c.js'] }, { resourceGroupId: 'untracked', resources: ['file:d.js'] }]);
  assert.ok(token);
  assert.deepEqual([(await h.next('messageAction')).running, (await h.next('messageAction')).running], [true, false]);

  // Comparisons.
  const [original, modified] = ['a', 'b'].map(name => pathToFileURL(join(root, name + '.txt')).href);
  const gutter = { original, modified, inline: false, writable: true };
  const tab = { id: 'changes:4', kind: 'changes', groupId: 1, editorIndex: 0 };
  const places = ['multiDiffEditor/content', 'diffEditor/gutter/hunk', 'diffEditor/gutter/selection']
    .map(name => ({ key: name, name, tab, ...(name.startsWith('diff') && { gutter }) }));
  h.send({ type: 'menuPlaces', places });
  const press = async (place, change) => {
    h.send({ type: 'placeCommand', command: 'every.' + place.name, place, change });
    return h.message();
  };
  assert.deepEqual(await press(places[0]), ['multiDiffEditor/content', 'multi-diff-editor:changes:4']);
  h.send({ type: 'tabMenu', id: 1, tab });
  assert.ok((await h.next('tabMenu')).items.some(item => item.title === 'editor/title/context'));
  h.send({ type: 'tabCommand', command: 'every.editor/title/context', tab });
  assert.deepEqual(await h.message(), ['editor/title/context', 'multi-diff-editor:changes:4', { groupId: 1, editorIndex: 0 }]);
  const source = { ...places[0], tab: { ...tab, source: 'mem:/list' } };
  assert.deepEqual(await press(source), ['multiDiffEditor/content', 'mem:list']);
  const texts = ['one\r\ntwo\r\nthree\r\n', 'one\nTWO new\nthree\nfour\n'];
  const uris = { originalUri: 'file:a.txt', modifiedUri: 'file:b.txt' };
  const [, hunk] = await press(places[1], { texts, lines: [1, 2, 1, 2] });
  assert.deepEqual(hunk, {
    mapping: {
      original: { startLineNumber: 2, endLineNumberExclusive: 3 }, modified: { startLineNumber: 2, endLineNumberExclusive: 3 },
      innerChanges: [{ originalRange: hunk.mapping.innerChanges[0].originalRange, modifiedRange: hunk.mapping.innerChanges[0].modifiedRange }],
    },
    originalWithModifiedChanges: 'one\r\nTWO new\r\nthree\r\n', ...uris,
  });
  // Only the letters that differ in the selected text: the word, but not the line after it.
  const [, selected] = await press(places[2], { texts, lines: [1, 2, 1, 2], selections: [[[1, 0], [1, 2]]] });
  assert.equal(selected.originalWithModifiedChanges.split('\r\n').length, 4);
  assert.match(selected.originalWithModifiedChanges, /^one\r\nTWO/);
  await h.stop();
});
