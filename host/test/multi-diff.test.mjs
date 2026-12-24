import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

function extension(p) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'changes', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, Uri, window, workspace } = require('vscode');
    const uri = value => value && Uri.parse(value);
    const report = task => task.then(() => 'shown', error => error.message).then(window.showInformationMessage);
    exports.activate = async context => {
      context.subscriptions.push(
        workspace.registerTextDocumentContentProvider('mem', { async provideTextDocumentContent(uri) {
          if (uri.path === '/asks') return window.showInformationMessage('Which text?', 'This one');
          if (uri.path === '/broken') throw new Error('The server is asleep.');
          return uri.path === '/data' ? 'a\\0b' : 'text of ' + uri.path + '\\n';
        } }),
        commands.registerCommand('test.changes', files => report(commands.executeCommand('vscode.changes', 'Review',
          files.map(file => file.map(uri))))),
        commands.registerCommand('test.editor', ({ source, files, reveal }) => report(commands.executeCommand('_workbench.openMultiDiffEditor', {
          title: 'Several', multiDiffSourceUri: uri(source), reveal: reveal && { modifiedUri: uri(reveal[0]), range: { startLineNumber: reveal[1] } },
          resources: files?.map(([originalUri, modifiedUri]) => ({ originalUri: uri(originalUri), modifiedUri: uri(modifiedUri) })),
        }))));
      const known = new Set(await commands.getCommands());
      const ids = ['vscode.changes', '_workbench.openMultiDiffEditor', 'multiDiffEditor.goToNextChange',
        'multiDiffEditor.goToPreviousChange', 'multiDiffEditor.goToFile', 'multiDiffEditor.collapseAll', 'multiDiffEditor.expandAll'];
      window.showInformationMessage(JSON.stringify({
        variant: workspace.getConfiguration('multiDiffEditor').inspect('experimental.variant').defaultValue,
        missing: ids.filter(id => !known.has(id)),
      }));
    };
  `);
}

test('extensions open the changes of several files, whose texts are only read when the window asks', async t => {
  const p = project(t);
  extension(p);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), { variant: 'cards', missing: [] });
  const file = fileUri(p.path);
  h.send({ type: 'command', id: 'test.changes', args: [[
    ['mem:/name', 'mem:/old', file], ['mem:/new', null, 'mem:/new'], ['mem:/gone', 'mem:/gone', null],
  ]] });
  let { requestId, ...request } = await h.next('multiDiff');
  assert.deepEqual(request, {
    type: 'multiDiff', title: 'Review',
    files: [{ original: 'mem:/old', modified: file }, { modified: 'mem:/new' }, { original: 'mem:/gone' }],
  });
  h.result({ requestId });
  assert.equal((await h.next('message')).text, 'shown');

  h.send({ type: 'command', id: 'test.editor', args: [{ source: 'list:/one', files: [['mem:/a', 'mem:/b'], ['mem:/c', 'mem:/d']], reveal: ['mem:/d', 7] }] });
  ({ requestId, ...request } = await h.next('multiDiff'));
  assert.deepEqual(request, {
    type: 'multiDiff', title: 'Several', source: 'list:/one', reveal: [1, 6],
    files: [{ original: 'mem:/a', modified: 'mem:/b' }, { original: 'mem:/c', modified: 'mem:/d' }],
  });
  h.result({ requestId }, 'The window is busy.', false);
  assert.equal((await h.next('message')).text, 'The window is busy.');
  h.send({ type: 'command', id: 'test.editor', args: [{}] });
  assert.equal((await h.next('message')).text, 'Expected a source or a list of resources');

  const read = async (id, original, modified) => {
    h.send({ type: 'multiDiffText', id, original, modified });
    const { type, ...reply } = await h.next('multiDiffText');
    return reply;
  };
  assert.deepEqual(await read(1, 'mem:/old', file), { id: 1, texts: ['text of /old\n', 'source'], encoding: 'utf8' });
  assert.deepEqual(await read(2, null, 'mem:/new'), { id: 2, texts: ['', 'text of /new\n'] });
  const broken = await read(3, 'mem:/broken', 'mem:/new');
  assert.equal(broken.binary, false);
  assert.match(broken.error, /asleep/);
  assert.equal((await read(4, 'mem:/data', 'mem:/new')).binary, true);

  // A provider that waits for the window holds up nothing else.
  h.send({ type: 'multiDiffText', id: 5, original: null, modified: 'mem:/asks' });
  const question = await h.next('pick');
  assert.deepEqual(question.items.map(item => item.label), ['This one']);
  assert.deepEqual((await read(6, null, 'mem:/new')).texts, ['', 'text of /new\n']);
  h.result(question, 0);
  assert.deepEqual((await h.next('multiDiffText')).texts, ['', 'This one']);

  // Two sides of data open as an ordinary comparison.
  h.send({ type: 'openMultiDiffPair', title: 'photo.png', original: 'mem:/a', modified: 'mem:/b' });
  const pair = await h.next('diff');
  assert.deepEqual([pair.title, pair.before, pair.after], ['photo.png', 'text of /a\n', 'text of /b\n']);
  h.result(pair);
  await h.stop(/Error: (The window is busy|Expected a source)/g);
});
