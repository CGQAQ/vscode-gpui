import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, 'test/review-comments-fixture');
  const doc = { type: 'document', path: p.path, active: true, languageId: 'javascript', version: 7,
    text: 'first\nA😀 line\nthird\nfourth\nfifth' };
  const uri = fileUri(p.path);
  const run = (id, ...args) => h.send({ type: 'command', id: 'review.' + id, args });
  const configure = (...args) => run('configure', ...args);
  const inspect = () => { run('inspect'); return h.message(); };
  const next = async predicate => {
    for (;;) {
      const snapshot = await h.next('reviewComments');
      if (predicate(snapshot)) return snapshot;
    }
  };
  const find = async predicate => (await next(s => s.threads.some(predicate))).threads.find(predicate);
  const act = ({ controller, handle, revision }, op, args = {}) =>
    h.send({ type: 'reviewComment', controller, handle, revision, op, ...args });
  const invoke = (thread, id, form = 'title', fields) =>
    act(thread, 'command', { id: 'review.' + id, form, ...fields });
  h.send(doc);
  run('seed');
  const initial = await next(s => s.controllers[0]?.ranges.length && s.threads[0]?.label === 'Check this line');
  const [thread] = initial.threads;
  return { h, p, doc, uri, initial, thread, run, configure, inspect, next, find, act, invoke };
}

const icons = { resolve: { icon: '\u{eab2}', iconId: 'check' }, edit: { icon: '\u{ea73}', iconId: 'edit' } };
const menu = (id, label, whenEmpty = true, whenFilled = true) => ({ id: 'review.' + id, label, whenEmpty, whenFilled, ...icons[id] });

test('review registration, scoped actions and controller disposal use real VS Code objects', async t => {
  const { h, p, uri, initial, thread, run, configure, invoke, find, next, inspect } = await setup(t);
  const [controller] = initial.controllers;
  const [note] = thread.comments;
  assert.equal(initial.resource, uri);
  assert.equal(controller.label, 'Code Review');
  assert.equal(controller.handle, thread.controller);
  assert.equal(controller.fileComments, true);
  assert.deepEqual(controller.ranges, [[0, 0, 3, 6]]);
  assert.equal(thread.uri, uri);
  assert.equal(thread.path, p.path);
  assert.deepEqual(thread.range, [1, 0, 1, 8]);
  assert.equal(thread.expanded, true);
  assert.equal(thread.resolved, false);
  assert.equal(thread.unresolved, true);
  assert.equal(thread.draft, false);
  assert.equal(thread.placeholder, 'Write a reply');
  assert.deepEqual(thread.actions, [menu('resolve', 'Resolve')]);
  assert.deepEqual(thread.replyActions, [menu('reply', 'Reply', false)]);
  assert.equal(note.markdown, true);
  assert.equal(note.body, 'Check **this** line.');
  assert.equal(note.author, 'Ada');
  assert.equal(note.label, 'Reviewer');
  assert.equal(note.timestamp, '2025-01-02T03:04:05.000Z');
  assert.deepEqual(note.actions, [menu('edit', 'Edit')]);
  assert.deepEqual(note.editActions, []);
  configure('outdated');
  await find(item => item.outdated && item.resolved && !item.unresolved);
  configure('range', [2, 0, 2, 5]);
  await find(item => item.range?.[0] === 2);
  configure('context', undefined);
  await find(item => !item.actions.length && !item.comments[0].actions.length);
  configure('remove');
  await next(s => s.controllers.length === 1 && !s.threads.length);
  run('dispose');
  await next(s => !s.controllers.length && !s.threads.length);
  invoke(thread, 'resolve');
  assert.deepEqual((await inspect()).calls, []);
  await h.stop();
});

test('only currently enabled actions run and replies retain the extension thread and text', async t => {
  const { h, thread, configure, inspect, find, invoke } = await setup(t);
  configure('lock', true);
  const locked = await find(item => item.actions.some(a => !a.whenFilled));
  assert.deepEqual(locked.actions, [menu('resolve', 'Resolve', false, false)]);
  invoke(locked, 'resolve');
  invoke(locked, 'reply', 'reply', { text: 'blocked' });
  configure('lock', false);
  const ready = await find(item => item.actions.some(a => a.whenFilled));
  const comment = ready.comments[0].id;
  invoke(ready, 'hidden', 'title', { comment });
  invoke(ready, 'reply', 'reply', { text: '' });
  invoke(ready, 'resolve', 'reply', { text: 'wrong form' });
  invoke(ready, 'resolve');
  const resolved = await find(item => item.resolved);
  assert.notEqual(thread.revision, resolved.revision);
  invoke(ready, 'reply', 'reply', { text: 'stale' });
  const text = 'Reviewed 😀\n  Keep this indent.';
  invoke(resolved, 'reply', 'reply', { text, token: 78 });
  assert.equal((await h.next('reviewSubmitted')).token, 78);
  const replied = await find(item => item.comments.length === 2);
  assert.equal(replied.comments[1].body, text);
  assert.equal(replied.comments[1].markdown, false);
  configure('reply', false);
  const readOnly = await find(item => !item.canReply);
  assert.deepEqual(readOnly.replyActions, []);
  invoke(readOnly, 'reply', 'reply', { text: 'disabled' });
  const state = await inspect();
  assert.equal(state.state, 1);
  assert.deepEqual(state.replies, [text]);
  assert.deepEqual(state.calls, ['resolve', 'reply']);
  await h.stop();
});

test('edit and reaction callbacks receive the original comment with Markdown and reactor metadata', async t => {
  const { h, thread, act, configure, inspect, find, invoke } = await setup(t);
  const [note] = thread.comments;
  const [{ picture, ...agree }] = note.reactions;
  assert.deepEqual([agree, note.reactions.length], [{ label: 'Agree', count: 1, active: false, enabled: true, reactors: ['Lin'] }, 1]);
  assert.match(picture.path, /reaction\.svg$/);
  const comment = note.id;
  invoke(thread, 'save', 'edit', { comment, text: 'not editing' });
  invoke(thread, 'edit', 'title', { comment });
  const editing = await find(item => item.comments[0].editing);
  assert.deepEqual(editing.comments[0].editActions, [menu('save', 'Save', false)]);
  const text = 'Changed **review**.';
  invoke(editing, 'save', 'edit', { comment, text });
  const updated = await find(item => item.comments[0].body === text && !item.comments[0].editing);
  assert.equal(updated.comments[0].id, comment);
  assert.equal(updated.comments[0].markdown, true);
  act(thread, 'reaction', { comment, index: 0 });
  act(updated, 'reaction', { comment, index: 99 });
  act(updated, 'reaction', { comment, index: 0 });
  const reacted = await find(item => item.comments[0].reactions[0].active);
  assert.equal(reacted.comments[0].reactions[0].count, 2);
  configure('reactions');
  const disabled = await find(item => !item.comments[0].reactions[0].enabled);
  act(disabled, 'reaction', { comment, index: 0 });
  const state = await inspect();
  assert.deepEqual(state.calls, ['edit', 'save', 'reaction']);
  assert.deepEqual(state.reaction, ['Agree', 1, false, ['Lin']]);
  await h.stop();
});

test('ranges that end behind their line or behind the file are cut there', async t => {
  const { h, thread, run, configure, find, next } = await setup(t);
  configure('wide', [[1, 0, 1, 9999], [3, 2, 900, 0], [2, 70, 2, 90]]);
  const { controllers: [{ ranges }] } = await next(s => s.controllers[0]?.ranges[0]?.[0] === 1);
  assert.deepEqual(ranges, [[1, 0, 1, 8], [3, 2, 4, 5], [2, 5, 2, 5]]);
  configure('range', [1, 1, 1, 9999]);
  await find(item => item.handle === thread.handle && item.range?.[1] === 1);
  run('reveal');
  const { anchor, activePosition } = await h.next('selection');
  assert.deepEqual([anchor, activePosition], [{ line: 1, character: 1 }, { line: 1, character: 8 }]);
  await h.stop();
});

test('reveal, active thread, hide and collapse synchronize with the extension', async t => {
  const { h, p, thread, act, run, next, inspect } = await setup(t);
  run('reveal');
  const { reveal } = await next(s => s.reveal?.handle === thread.handle);
  assert.equal(reveal.controller, thread.controller);
  assert.equal(reveal.comment, thread.comments[0].id);
  assert.equal(reveal.focusReply, true);
  assert.equal(reveal.preserveFocus, false);
  const selection = await h.next('selection');
  assert.equal(selection.path, p.path);
  assert.deepEqual(selection.anchor, { line: 1, character: 0 });
  assert.deepEqual(selection.activePosition, { line: 1, character: 8 });
  assert.equal((await h.next('revealRange')).path, p.path);
  // The list of comments goes to a thread to read it, or to write a reply.
  for (const reply of [undefined, true]) {
    act(thread, 'reveal', { comment: thread.comments[0].id, reply });
    const shown = await next(s => s.reveal?.focusReply === !!reply);
    assert.equal(shown.reveal.handle, thread.handle);
  }
  act(thread, 'active', { comment: thread.comments[0].id });
  assert.equal((await inspect()).active, true);
  h.send({ type: 'reviewComment', op: 'active' });
  assert.equal((await inspect()).active, false);
  run('hide');
  const hidden = await next(s => s.hide?.handle === thread.handle);
  act(hidden.threads[0], 'collapse', { expanded: false });
  assert.equal((await inspect()).expanded, false);
  act(hidden.threads[0], 'collapse', { expanded: true });
  assert.equal((await inspect()).expanded, true);
  await h.stop();
});

test('editor toolbar actions get reply and edit arguments without submitting either composer', async t => {
  const { h, configure, find, invoke, inspect } = await setup(t);
  configure('toolbar');
  const thread = await find(item => item.replyActions.some(a => a.id === 'review.preview'));
  assert.deepEqual(thread.replyActions, [menu('reply', 'Reply', false), menu('preview', 'Preview', false)]);
  invoke(thread, 'preview', 'reply', { text: 'Pending reply', token: 51 });
  assert.deepEqual(await h.message(), { preview: 'Pending reply' });
  const comment = thread.comments[0].id;
  invoke(thread, 'edit', 'title', { comment });
  const editing = await find(item => item.comments[0].editing);
  assert.deepEqual(editing.comments[0].editActions, [menu('save', 'Save', false), menu('preview', 'Preview', false)]);
  invoke(editing, 'preview', 'edit', { comment, text: 'Pending edit', token: 52 });
  assert.deepEqual(await h.message(), { preview: 'Pending edit' });
  assert.deepEqual((await inspect()).replies, []);
  invoke(editing, 'save', 'edit', { comment, text: 'Final edit', token: 53 });
  assert.equal((await h.next('reviewSubmitted')).token, 53);
  await find(item => !item.comments[0].editing && item.comments[0].body === 'Final edit');
  await h.stop();
});

test('a posting draft cannot be moved, discarded or submitted twice before its provider updates', async t => {
  const { h, thread, uri, configure, find, act, invoke, inspect } = await setup(t);
  const range = [0, 0, 0, 2];
  h.send({ type: 'reviewComment', op: 'create', controller: thread.controller, uri, range });
  const draft = await find(item => item.draft);
  configure('holdReply');
  await inspect();
  const text = 'One post';
  invoke(draft, 'reply', 'reply', { text, token: 71 });
  assert.equal(await h.message(), 'posting');
  invoke(draft, 'reply', 'reply', { text, token: 72 });
  act(draft, 'move', { uri, range: [2, 0, 2, 1] });
  act(draft, 'discard');
  configure('releaseReply');
  assert.equal((await h.next('reviewSubmitted')).token, 72);
  // The command has finished but the extension's update can still be waiting
  // for the upstream thread notification debounce.
  act(draft, 'discard');
  invoke(draft, 'reply', 'reply', { text, token: 73 });
  const posted = await find(item => item.handle === draft.handle && !item.draft);
  assert.deepEqual(posted.comments.map(c => c.body), [text]);
  assert.deepEqual(posted.range, range);
  assert.deepEqual((await inspect()).replies, [text]);
  await h.stop();
});

test('a failed edit leaves the composer open and only acknowledges a successful retry', async t => {
  const { h, thread, invoke, configure, find, inspect } = await setup(t);
  const comment = thread.comments[0].id;
  invoke(thread, 'edit', 'title', { comment });
  const editing = await find(item => item.comments[0].editing);
  configure('rejectSave', true);
  await inspect();
  invoke(editing, 'save', 'edit', { comment, text: 'Unsaved draft', token: 61 });
  assert.match((await h.next('error')).text, /Review save rejected/);
  // Code OSS eagerly changed the original comment. A refresh of the native
  // menu must not mistake that for a successful form submission.
  assert.equal((await inspect()).comments[0], 'Unsaved draft');
  configure('lock', true);
  const after = await find(item => !item.actions[0].whenEmpty);
  assert.equal(after.comments[0].editing, true);
  assert.equal(after.comments[0].body, thread.comments[0].body);
  assert.equal(after.revision, editing.revision);
  assert.ok(!h.pendingTypes().includes('reviewSubmitted'));
  configure('rejectSave', false);
  await inspect();
  invoke(after, 'save', 'edit', { comment, text: 'Revised draft', token: 62 });
  assert.equal((await h.next('reviewSubmitted')).token, 62);
  await find(item => !item.comments[0].editing && item.comments[0].body === 'Revised draft');
  await h.stop(/Error: Review save rejected/g);
});

test('unchanged commenting ranges stay quiet through edits and duplicate document snapshots', async t => {
  const { h, doc, thread, configure, inspect } = await setup(t);
  configure('reportRanges');
  await inspect();
  h.send(doc);
  h.send({ ...doc, version: 8, text: doc.text + ' changed' });
  assert.deepEqual(await h.message(), { supplied: 8 });
  assert.deepEqual((await inspect()).requests.map(([, version]) => version), [7, 8]);
  configure('lock', true);
  const refreshed = await h.next('reviewComments');
  assert.equal(refreshed.threads[0].revision, thread.revision);
  assert.equal(refreshed.threads[0].actions[0].whenFilled, false);
  await h.stop();
});

test('templates enforce resource and range, can move, accept replies and discard only drafts', async t => {
  const { h, thread, uri, p, act, find, invoke, inspect, next, configure } = await setup(t);
  const create = (range, resource = uri) => h.send({
    type: 'reviewComment', op: 'create', controller: thread.controller, uri: resource, range,
  });
  create([0, 0, 0, 1], fileUri(join(p.root, 'other.js')));
  create([4, 0, 4, 3]); // Valid model range, outside the commenting range.
  create([1, 2, 1, 3]); // The first offset splits the surrogate pair for 😀.
  create([0, 0, 0, 5]);
  const draft = await find(item => item.draft && item.expanded && item.range?.[0] === 0);
  assert.deepEqual(draft.actions, []);
  assert.deepEqual(draft.replyActions, [menu('reply', 'Reply', false)]);
  assert.deepEqual(draft.comments, []);
  // Wait for an independent debounced update after template creation. The
  // template's implicit expansion must leave its form revision intact.
  configure('outdated');
  const settled = await next(s => s.threads.some(item => item.outdated));
  assert.equal(settled.threads.length, 2);
  assert.equal(settled.threads.find(item => item.draft).revision, draft.revision);
  const range = [2, 1, 2, 4];
  act(draft, 'move', { uri, range });
  const moved = await find(item => item.draft && item.range?.[0] === 2);
  assert.deepEqual(moved.range, range);
  assert.equal(moved.handle, draft.handle);
  invoke(moved, 'reply', 'reply', { text: 'New note' });
  const posted = await find(item => item.handle === moved.handle && !item.draft && item.comments.length > 0);
  assert.deepEqual((await inspect()).lastReply, { uri, range });
  act(posted, 'discard');
  create();
  const file = await next(s => s.threads.some(item => item.draft && !item.range));
  assert.equal(file.threads.length, 3);
  const fileDraft = file.threads.find(item => item.draft);
  act(fileDraft, 'discard');
  const remaining = await next(s => s.threads.length === 2 && s.threads.every(item => !item.draft));
  assert.ok(remaining.threads.some(item => item.handle === posted.handle));
  invoke(fileDraft, 'reply', 'reply', { text: 'deleted' });
  assert.deepEqual((await inspect()).replies, ['New note']);
  assert.ok(!h.pendingTypes().includes('open'));
  await h.stop();
});

test('a superseded range request is cancelled and disposed providers cannot create threads', async t => {
  const { h, doc, uri, thread, next, configure, inspect, act } = await setup(t);
  configure('delay');
  assert.equal(await h.message(), 'waiting');
  h.send({ ...doc, version: 8, text: 'one\nsecond line' });
  assert.equal(await h.message(), 'cancelled');
  const fresh = await next(s => s.controllers[0]?.ranges[0]?.[2] === 1);
  assert.deepEqual(fresh.controllers[0].ranges, [[0, 0, 1, 11]]);
  assert.deepEqual((await inspect()).requests.at(-1), [uri, 8]);
  configure('ranges', false);
  await next(s => s.controllers[0]?.ranges.length === 0 && !s.controllers[0].fileComments);
  h.send({ type: 'reviewComment', op: 'create', controller: thread.controller, uri, range: [0, 0, 0, 1] });
  act(thread, 'active');
  configure('ranges', true);
  const restored = await next(s => s.controllers[0]?.ranges[0]?.[2] === 1);
  assert.equal(restored.threads.length, 1);
  await h.stop();
});

test('extensions can discover and invoke built-in review commands', async t => {
  const { h, configure } = await setup(t);
  const focus = ['workbench.panel.comments', 'workbench.action.focusCommentsPanel'];
  const actions = [
    'workbench.action.addComment', 'workbench.action.focusCommentOnCurrentLine',
    'editor.action.nextCommentThreadAction', 'editor.action.previousCommentThreadAction',
    'editor.action.submitComment', 'workbench.action.hideComment', 'workbench.action.toggleCommenting',
    'workbench.action.collapseAllComments', 'workbench.action.collapseVisibleComments',
    'workbench.action.expandAllComments', 'workbench.action.expandUnresolvedComments',
    'commentsFocusFilter', 'comments.collapse', 'comments.expand',
  ];
  configure('commands', [...focus, ...actions]);
  assert.deepEqual(await h.message(), [...focus, ...actions]);
  for (const _ of focus) await h.next('focusComments');
  for (const id of actions) {
    const command = await h.next('commentCommand');
    assert.equal(command.id, id);
    if (id === 'workbench.action.addComment') assert.equal(command.file, true);
  }
  await h.stop();
});

test('extensions read the settings of comments, and values of the project change them', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({
    'comments.openView': 'never', 'comments.maxHeight': false,
  }));
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'reader', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { window, workspace } = require('vscode');
    exports.activate = () => {
      const settings = workspace.getConfiguration('comments');
      const names = ['visible', 'openView', 'openPanel', 'useRelativeTime', 'maxHeight', 'collapseOnResolve',
        'thread.confirmOnCollapse'];
      return window.showInformationMessage(JSON.stringify(names.map(name => [settings.inspect(name).defaultValue, settings.get(name)])));
    };`);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [
    [true, true], ['firstFile', 'never'],
    ['openOnSessionStartWithComments', 'openOnSessionStartWithComments'],
    [true, true], [true, false], [true, true],
    ['whenHasUnsubmittedComments', 'whenHasUnsubmittedComments']]);
  await h.stop();
});

test('proposed menus use the thread resource, and reveal opens that file before selecting the range', async t => {
  const { h, p, doc, thread, act, run, find, invoke, inspect, next } = await setup(t);
  const path = join(p.root, 'review-alternate.js');
  const uri = fileUri(path);
  run('seed', uri);
  const other = await find(item => item.uri === uri && item.label === thread.label);
  // The fixture opted in to additional actions, but not the peek context menu.
  assert.deepEqual(other.actions, [menu('resolve', 'Resolve'), menu('pin', 'Pin')]);
  invoke(thread, 'resolve'); // Controller and thread were both replaced.
  invoke(other, 'pin');
  const pinned = await find(item => item.label === 'Pinned');
  act(pinned, 'reveal', { comment: pinned.comments[0].id });
  const open = await h.next('open');
  assert.equal(open.path, path);
  h.send({ ...doc, path, version: 9 });
  h.result(open);
  const revealed = await next(s => s.reveal?.handle === pinned.handle);
  assert.equal(revealed.resource, uri);
  assert.equal((await h.next('selection')).path, path);
  assert.equal((await h.next('revealRange')).path, path);
  assert.deepEqual((await inspect()).calls, ['pin']);
  await h.stop();
});

test('both sides of a comparison have discussions, also those of a version from Git', async t => {
  const { h, doc, uri, run, configure, next, find, act } = await setup(t);
  const at = (line, character) => ({ line, character });
  const original = uri.replace('file:', 'code-gpui-head:');
  const tab = { id: 'review', kind: 'diff', title: 'Review', original, modified: uri, diffVersion: 7 };
  h.send({ type: 'diffDocument', tabId: tab.id, original, modified: uri, version: 7, before: 'first\nolder\nlast\n', text: doc.text });
  h.send({ type: 'tabs', active: 0, tabs: [tab], groups: [{ id: 1, active: 0, indices: [0] }] });
  const left = { id: 'more:review old', uri: original, side: 'old', version: 7, selections: [[at(0, 0), at(0, 0)]], ranges: [{ start: at(0, 0), end: at(2, 0) }] };
  // Files in lists have them, too, and peeks have none.
  const listed = { ...left, id: 'more:list old 0', uri: original + '.other', version: 8 };
  const peek = { ...left, id: 'more:peek', uri: 'peek:/a.js', side: undefined, version: 9 };
  const texts = [listed, peek].map(({ id, version }) => ({ id, version, text: 'first\nolder\nlast' }));
  h.send({ type: 'moreEditors', active: null, texts, editors: [left, listed, peek] });
  configure('wide', [[0, 0, 1, 3]]);
  const seen = await next(s => [s, ...s.others].filter(place => place.controllers[0]?.ranges.length).length === 3);
  const resources = [seen, ...seen.others].map(place => place.resource).filter(Boolean);
  assert.deepEqual([resources.length, resources.filter(name => name.startsWith('peek:'))], [3, []]);
  const { resource } = seen.others.find(place => place.resource.startsWith('git:') && !place.resource.includes('.other'));
  const { resource: other } = seen.others.find(place => place.resource.includes('.other'));
  assert.match(decodeURIComponent(resource), /"ref":"HEAD"/);

  run('seed', resource);
  const thread = await find(item => item.uri === resource && item.label === 'Check this line');
  assert.ok(thread.expanded && !thread.path);
  act(thread, 'reveal', { comment: thread.comments[0].id });
  // The comparison stays, and nothing else opens.
  const revealed = await next(s => s.reveal?.handle === thread.handle);
  assert.equal(revealed.reveal.preserveFocus, false);
  const select = await h.next('moreSelect');
  assert.deepEqual([select.id, select.version, select.selections[0][0].line], [left.id, 7, 1]);
  assert.equal((await h.next('moreReveal')).id, left.id);

  configure('wide', [[0, 0, 1, 3]]);
  await next(s => s.others.some(place => place.resource === resource && place.controllers[0]?.ranges.length));
  h.send({ type: 'reviewComment', op: 'create', controller: thread.controller, uri: resource, range: [0, 0, 0, 5] });
  const draft = await find(item => item.draft);
  assert.deepEqual([draft.uri, draft.range], [resource, [0, 0, 0, 5]]);

  // The list with the file is in front, beside the comparison.
  const tabs = [tab, { id: 'list', kind: 'changes', title: 'List' }];
  h.send({ type: 'tabs', active: 1, tabs, groups: [{ id: 1, active: 0, indices: [0] }, { id: 2, active: 1, indices: [1] }] });
  h.send({ type: 'moreEditors', active: listed.id, texts: [], editors: [left, listed] });
  run('seed', other);
  const inList = await find(item => item.uri === other && item.label === 'Check this line');
  // Its other side can have the editor of a tab, so the file has a mark.
  h.send({ type: 'moreEditors', active: null, chosen: listed.version, texts: [], editors: [left, listed] });
  act(inList, 'reveal', { comment: inList.comments[0].id });
  assert.equal((await h.next('moreSelect')).id, listed.id);

  // A text that nobody can see takes no discussion.
  h.send({ type: 'moreEditors', active: null, texts: [], editors: [] });
  const alone = await next(s => !s.others.some(place => place.resource === resource));
  assert.deepEqual([alone, ...alone.others].map(place => place.resource).filter(Boolean), [uri]);
  await h.stop();
});

test('discussions about a cell are always open', async t => {
  const { run, configure, find, h } = await setup(t);
  const uri = 'vscode-notebook-cell:/data/plan.ipynb#W0sZmlsZQ%3D%3D';
  run('seed', uri);
  const mine = item => item.uri === uri;
  const open = await find(item => mine(item) && item.label === 'Check this line');
  assert.ok(open.expanded && open.comments[0].reactions[0].picture);
  run('hide');
  configure('context', undefined);
  assert.ok((await find(item => mine(item) && !item.comments[0].actions.length)).expanded);
  await h.stop();
});
