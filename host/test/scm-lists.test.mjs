import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

function extension(p, enabledApiProposals) {
  const view = (command, when) => ({ command, group: 'inline', when });
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'groups', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'], enabledApiProposals,
    contributes: {
      commands: [{ command: 'test.view', title: 'View Changes' }],
      menus: { 'scm/resourceGroup/context': [view('test.view', 'multiDiffEditorEnableViewChanges')] },
    },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, scm, Uri, window, workspace } = require('vscode');
    exports.activate = context => {
      const root = workspace.workspaceFolders[0].uri;
      const file = name => Uri.joinPath(root, name);
      const mem = (scheme, name) => Uri.parse(scheme + ':/' + name);
      const control = scm.createSourceControl('test', 'Test', root);
      const several = control.createResourceGroup('several', 'Several', { multiDiffEditorEnableViewChanges: true });
      const plain = control.createResourceGroup('plain', 'Plain');
      const state = (name, original, modified, command = 'vscode.open') => ({ resourceUri: file(name),
        multiDiffEditorOriginalUri: original, multiFileDiffEditorModifiedUri: modified,
        command: { command, title: 'Open', arguments: [file(name)] } });
      const states = {
        b: state('b.txt', mem('was', 'b.txt'), file('b.txt')),
        a: state('a.txt', undefined, file('a.txt')),
        c: state('c.txt', mem('was', 'c.txt'), undefined),
        own: state('own.txt', mem('was', 'own.txt'), file('own.txt'), 'test.own'),
        without: state('without.txt'),
      };
      const set = names => { several.resourceStates = names.map(name => states[name]); };
      set(['b', 'without', 'own', 'a']);
      plain.resourceStates = [states.b];
      const report = task => task.then(() => 'shown', error => error.message).then(window.showInformationMessage);
      context.subscriptions.push(control,
        commands.registerCommand('test.own', uri => window.showInformationMessage('own ' + uri.path.split('/').pop())),
        commands.registerCommand('test.set', set),
        commands.registerCommand('test.view', group => report(commands.executeCommand('_workbench.openScmMultiDiffEditor', {
          title: 'Mine: ' + group.label, repositoryUri: root, resourceGroupId: group.id }))),
        commands.registerCommand('test.group', (id, uri = root) => report(commands.executeCommand('_workbench.openScmMultiDiffEditor', {
          title: 'Mine', repositoryUri: uri ?? undefined, resourceGroupId: id }))));
    };
  `);
}

async function start(t, proposals) {
  const p = project(t);
  extension(p, proposals);
  const h = await launch(t, p, p.dir);
  let provider;
  while (!(provider?.groups.length === 2 && provider.groups.every(group => group.resources.length))) {
    const update = await h.next('scm');
    provider = update.provider;
    h.handle = update.handle;
  }
  const [group, plain] = provider.groups;
  const file = name => fileUri(join(p.root, name));
  const act = (op, resource, data) => h.send({ type: 'scm', op, handle: h.handle, group: group.handle,
    resource: group.resources.find(({ name }) => name === resource)?.handle, ...data });
  const shows = menu => JSON.stringify(provider.actions[menu]).includes('test.view');
  return { h, group, plain, file, act, shows };
}

const list = (h, active, ...lists) => h.send({ type: 'tabs', active,
  tabs: lists.map((data, id) => ({ kind: 'changes', id: 'list' + id, title: 'List', listVersion: id, ...data })) });

test('a group of an extension opens in one tab, which follows it', async t => {
  const { h, group, plain, file, act, shows } = await start(t, ['scmMultiDiffEditor']);
  // Only the group that asks for it gets the menu.
  assert.deepEqual([shows(group.menu), shows(plain.menu)], [true, false]);
  act('menu', undefined, { command: 'test.view' });
  const { requestId, type, ...shown } = await h.next('multiDiff');
  // Sorted by path, without the one that has nothing to compare.
  const files = [
    { modified: file('a.txt'), open: file('a.txt') },
    { original: 'was:/b.txt', modified: file('b.txt'), open: file('b.txt') },
    { original: 'was:/own.txt', modified: file('own.txt'), open: file('own.txt') },
  ];
  assert.equal(shown.title, 'Mine: Several');
  assert.deepEqual(shown.files, files);
  assert.match(shown.source, /^scm-multi-diff-source:/);
  h.result({ requestId });
  assert.equal((await h.next('message')).text, 'shown');

  const run = (id, ...args) => h.send({ type: 'command', id, args });
  // The window learns of the list again once, for it can be an old one.
  list(h, 0, { source: shown.source });
  assert.deepEqual((await h.next('multiDiffFiles')), { type: 'multiDiffFiles', source: shown.source, files });
  run('test.set', ['c', 'b']);
  assert.deepEqual((await h.next('multiDiffFiles')).files, [
    files[1], { original: 'was:/c.txt', open: file('c.txt') },
  ]);
  run('test.set', []);
  assert.deepEqual((await h.next('multiDiffFiles')).files, []);

  // Nobody hears of a list that was closed, or that is of something else.
  list(h, 0, { source: 'mem-list:/one' }, { source: 'scm-multi-diff-source:?broken' });
  run('test.set', ['a']);
  while ((await h.next('scm')).provider.count !== 2);
  run('test.group', 'missing');
  assert.equal((await h.next('message')).text, 'No source control has the group "missing"');
  assert.ok(!h.pendingTypes().includes('multiDiffFiles'));
  run('test.group', 'several', null);
  assert.equal((await h.next('message')).text, 'shown');
  await h.stop(/Error: No source control has/g);
});

test('a middle click opens the group at a file, or runs what the extension wants', async t => {
  const { h, act } = await start(t, ['scmMultiDiffEditor']);
  act('several', 'b.txt', { preserveFocus: true });
  const shown = await h.next('multiDiff');
  assert.deepEqual([shown.title, shown.reveal, shown.preserveFocus], ['Test: Several', [1, null], true]);
  h.result(shown);
  act('several', 'own.txt', { preserveFocus: true });
  assert.equal((await h.next('message')).text, 'own own.txt');
  await h.stop();
});

test('without the proposal nothing of it has an effect', async t => {
  const { h, group, plain, act, shows } = await start(t);
  assert.deepEqual([shows(group.menu), shows(plain.menu)], [false, false]);
  act('several', 'own.txt', {});
  assert.equal((await h.next('message')).text, 'own own.txt');
  await h.stop();
});
