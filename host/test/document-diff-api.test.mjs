import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

// Execute through the real extension API. Both consumers of a failed diff
// must be observed, including the completion promise when iteration fails.
function activate(context) {
  const show = result => v.window.showInformationMessage(JSON.stringify(result));
  const range = r => {
    if (!(r instanceof v.Range)) throw new Error('Expected a vscode.Range');
    return [r.start.line, r.start.character, r.end.line, r.end.character];
  };
  const pair = change => [range(change.originalRange), range(change.modifiedRange)];
  const change = item => [...pair(item), item.innerChanges?.map(pair)];
  const failure = error => error instanceof v.CancellationError ? 'cancelled' : error.message;
  let retained;
  context.subscriptions.push(v.workspace.registerTextDocumentContentProvider('review', {
    provideTextDocumentContent(uri) { return uri.query === 'first' ? 'before' : 'after'; },
  }));
  context.subscriptions.push(v.commands.registerCommand('test.documentDiff', async (a, b, options, action) => {
    const find = path => v.workspace.textDocuments.find(doc => doc.uri.fsPath === path);
    let original = find(a), modified = find(b);
    if (action === 'provider') {
      original = await v.workspace.openTextDocument(v.Uri.parse('review:/same.txt?first'));
      modified = await v.workspace.openTextDocument(v.Uri.parse('review:/same.txt?second'));
    }
    if (action === 'cells') {
      const book = v.workspace.notebookDocuments[0];
      original = book.cellAt(0).document;
      modified = book.cellAt(1).document;
    }
    if (action === 'retain') retained = modified;
    if (action === 'closed') {
      if (!retained.isClosed) throw new Error('Expected a closed document');
      modified = retained;
    }
    const source = action === 'before' || action === 'during' ? new v.CancellationTokenSource() : undefined;
    try {
      if (action === 'before') source.cancel();
      const response = v.workspace.getTextDiff(original, modified, options, source?.token);
      if (action === 'during') source.cancel();
      const changes = (async () => {
        const items = [];
        for await (const item of response.changes) items.push(change(item));
        return items;
      })();
      const complete = response.complete.then(result => ({
        identical: result.identical, mayBeIncomplete: result.mayBeIncomplete,
        moves: result.moves.map(move => [...pair(move), move.changes.map(change)]),
      }));
      const [stream, result] = await Promise.all([changes.catch(failure), complete.catch(failure)]);
      show({ changes: stream, complete: result });
    } catch (error) { show({ rejected: failure(error) }); }
    finally { source?.dispose(); }
  }));
}

async function setup(t, left, right, { enabled = true, extensions = [] } = {}) {
  const p = project(t);
  const extension = join(p.dir, 'document-diff');
  mkdirSync(extension);
  writeFileSync(join(extension, 'package.json'), JSON.stringify({
    name: 'diff', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.150.0' }, main: 'extension.cjs',
    enabledApiProposals: enabled ? ['documentDiff'] : [],
    contributes: { commands: [{ command: 'test.documentDiff', title: 'Compare documents' }] },
  }));
  writeFileSync(join(extension, 'extension.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  const h = await launch(t, p, extension, ...extensions);
  const path = join(p.root, 'other.txt');
  // Both disk files differ from their unsaved models.
  writeFileSync(path, 'disk');
  const doc = (file, version, text) => h.send({
    type: 'document', path: file, active: file === path, version, text, dirty: true, languageId: 'plaintext',
  });
  doc(p.path, 8, left);
  doc(path, 12, right);
  return {
    h, path, root: p.root, update: (version, text) => doc(path, version, text), close: () => h.send({ type: 'close', path }),
    diff(options, action) {
      h.send({ type: 'command', id: 'test.documentDiff', args: [p.path, path, options, action] });
      return h.message();
    },
  };
}

const summary = (identical = false, moves = []) => ({ identical, mayBeIncomplete: false, moves });
const beforeToAfter = {
  changes: [[[0, 0, 1, 0], [0, 0, 1, 0], [[[0, 0, 0, 6], [0, 0, 0, 5]]]]],
  complete: summary(),
};

test('workspace.getTextDiff uses the latest unsaved model, UTF-16 columns and logical lines', async t => {
  const { h, diff, update } = await setup(t, 'head\r\n😀 red fox\r\ntail', 'head\r\n😀 blue fox\r\ntail');
  assert.deepEqual(await diff(), {
    changes: [[[1, 0, 2, 0], [1, 0, 2, 0], [[[1, 3, 1, 6], [1, 3, 1, 7]]]]],
    complete: summary(),
  });
  update(13, 'head\n😀 red fox\ntail');
  update(12, 'stale');
  // The pinned worker compares model lines, ignoring the EOL delimiter.
  assert.deepEqual(await diff(), { changes: [], complete: summary(true) });
  update(14, 'head\n  😀 red fox\t\ntail');
  assert.deepEqual(await diff({ ignoreTrimWhitespace: true, maxComputationTimeMs: 0 }),
    { changes: [], complete: summary(false) });
  assert.equal((await diff()).changes.length, 1);
  await h.stop();
});

test('insertions and EOF deletions preserve zero-width ranges and exclusive line ends', async t => {
  const { h, diff, update } = await setup(t, 'head\nend\ninserted', 'head\nend');
  assert.deepEqual((await diff()).changes, [
    [[2, 0, 3, 0], [2, 0, 2, 0], [[[1, 3, 2, 8], [1, 3, 1, 3]]]],
  ]);
  update(13, 'head\nadded\nend\ninserted');
  assert.deepEqual((await diff()).changes, [
    [[1, 0, 1, 0], [1, 0, 2, 0], [[[1, 0, 1, 0], [1, 0, 2, 0]]]],
  ]);
  await h.stop();
});

test('computeMoves adds moved blocks with absolute line and inner change coordinates', async t => {
  const block = ['function moved() {', '  // a moved block', '  return 1;', '}'];
  const rest = Array.from({ length: 12 }, (_, i) => 'unchanged reference ' + i);
  const { h, diff } = await setup(t, ['start', ...block, ...rest, 'end'].join('\n'),
    ['start', ...rest, ...block, 'end'].join('\n').replace('return 1;', 'return 2;'));
  const ordinary = await diff();
  assert.deepEqual(ordinary.complete, summary());
  assert.equal(ordinary.changes.length, 2);
  const moved = await diff({ computeMoves: true, maxComputationTimeMs: 0 });
  assert.deepEqual(moved.changes, ordinary.changes);
  assert.deepEqual(moved.complete, summary(false, [
    [[1, 0, 5, 0], [13, 0, 17, 0], [
      [[3, 0, 4, 0], [15, 0, 16, 0], [[[3, 9, 3, 10], [15, 9, 15, 10]]]],
    ]],
  ]));
  await h.stop();
});

test('open provider documents retain distinct query identities, closed files do not fall back to disk', async t => {
  const { h, diff, close } = await setup(t, 'left', 'right');
  assert.deepEqual(await diff({}, 'provider'), beforeToAfter);
  assert.deepEqual((await diff({}, 'retain')).complete, summary());
  close();
  const unavailable = 'Could not compute diff. Make sure both documents are available.';
  assert.deepEqual(await diff({}, 'closed'), { changes: unavailable, complete: unavailable });
  assert.ok(!h.pendingTypes().includes('open'));
  await h.stop();
});

test('a dirty file takes precedence over a retained comparison until its last normal editor closes', async t => {
  const { h, path, diff, close } = await setup(t, 'baseline', 'draft');
  const tab = { id: 'review', kind: 'diff', title: 'Review', modified: fileUri(path), original: 'base:/other', diffVersion: 70 };
  h.send({ type: 'diffDocument', tabId: tab.id, modified: tab.modified, version: tab.diffVersion, text: 'baseline' });
  h.send({ type: 'tabs', active: 0, tabs: [tab] });
  assert.deepEqual((await diff()).complete, summary(false));
  close();
  assert.deepEqual(await diff(), { changes: [], complete: summary(true) });
  assert.ok(!h.pendingTypes().includes('open'));
  await h.stop();
});

test('notebook comparisons use stable cell handles after a removal and reflect unsaved edits', async t => {
  const { h, root, diff } = await setup(t, 'left', 'right', { extensions: ['../examples/notebook-extension'] });
  const path = join(root, 'cells.gpnb');
  writeFileSync(path, JSON.stringify({ cells: ['remove', 'before', 'after'].map(text => ({ text, language: 'plaintext' })) }));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id } } = await h.next('notebook');
  h.send({ type: 'notebook', op: 'arrange', id, order: [1, 2], cells: [] });
  assert.deepEqual(await diff({}, 'cells'), beforeToAfter);
  h.send({ type: 'notebook', op: 'text', id, handle: 2, text: 'before' });
  assert.deepEqual(await diff({}, 'cells'), { changes: [], complete: summary(true) });
  await h.stop();
});

test('pre-cancellation and mid-request cancellation settle both response paths', async t => {
  const { h, diff } = await setup(t, 'a', 'b');
  assert.deepEqual(await diff({}, 'before'), { changes: [], complete: 'cancelled' });
  assert.deepEqual(await diff({}, 'during'), { changes: 'cancelled', complete: 'cancelled' });
  assert.deepEqual((await diff()).complete, summary());
  await h.stop();
});

test('workspace.getTextDiff requires the documentDiff proposal', async t => {
  const { h, diff } = await setup(t, 'a', 'b', { enabled: false });
  assert.match((await diff()).rejected, /CANNOT use API proposal: documentDiff/);
  await h.stop();
});
