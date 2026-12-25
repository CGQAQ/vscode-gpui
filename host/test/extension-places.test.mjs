import assert from 'node:assert/strict';
import { test } from 'node:test';
import { extensionKinds, placeExtensions } from '../src/apart/places.mjs';
import { MOST, SPAN, hostOf } from '../src/apart/role.mjs';
import { createFilter, createOwners, register, route } from '../src/apart/routes.mjs';

const extension = (id, more) => ({ identifier: { value: id }, main: './main', ...more });
const web = (id, more) => extension(id, { main: undefined, browser: './web', ...more });
const ids = ({ hosts, left }) => [hosts.map(({ web, affinity, extensions }) =>
  [web, affinity, extensions.map(({ identifier }) => identifier.value).join(' ')]), left.map(({ identifier }) => identifier.value)];

test('an extension with only an entry for browsers runs in the host for the web', () => {
  assert.deepEqual(extensionKinds({ browser: 'a' }), ['web']);
  assert.deepEqual(extensionKinds({ main: 'a', browser: 'a' }), ['workspace']);
  assert.deepEqual(extensionKinds({ main: 'a', browser: 'a', extensionKind: ['web', 'ui'] }), ['web', 'ui']);
  assert.deepEqual(extensionKinds({ browser: 'a', extensionKind: 'ui' }), ['ui']);
  assert.deepEqual(extensionKinds({ main: 'a', extensionKind: ['-web'] }), ['ui', 'workspace']);

  const all = [extension('a.node'), web('a.web'), extension('a.both', { browser: './web' }),
    extension('a.theme', { main: undefined }), extension('a.first', { browser: './web', extensionKind: ['web', 'workspace'] })];
  assert.deepEqual(ids(placeExtensions(all)), [[[false, 0, 'a.theme a.node a.both'], [true, 0, 'a.web a.first']], []]);
  assert.deepEqual(ids(placeExtensions(all, { webWorker: false })), [[[false, 0, 'a.theme a.node a.both a.first']], ['a.web']]);
  assert.deepEqual(ids(placeExtensions([all[0]])), [[[false, 0, 'a.node']], []], 'no host without an extension for it');
  const far = placeExtensions([all[0]], { runsThere: true }).hosts.at(-1);
  assert.deepEqual([far.there, far.extensions], [true, []], 'the other computer has one for its files and tasks');
  assert.deepEqual(ids(placeExtensions([all[0]], { webWorker: true })), [[[false, 0, 'a.node'], [true, 0, '']], []]);
});

test('the same number means the same host, and extensions that need each other stay together', () => {
  const all = [extension('a.one'), extension('a.two'), extension('a.three', { extensionDependencies: ['A.Four'] }), extension('a.four'),
    web('a.web'), web('a.other')];
  const affinity = { 'a.one': 7, 'A.Two': 7, 'a.four': 2, 'a.other': 7, 'a.missing': 3 };
  assert.deepEqual(ids(placeExtensions(all, { affinity })), [[
    [false, 0, ''], [false, 1, 'a.one a.two'], [false, 2, 'a.three a.four'], [true, 0, 'a.web'], [true, 1, 'a.other']], []]);
  const notes = [];
  assert.deepEqual(ids(placeExtensions(all.slice(0, 2), { affinity: { 'a.one': 0, 'a.two': 1.5 } }, text => notes.push(text)))[0].length, 1);
  assert.equal(notes.length, 2);
  const remote = extension('a.remote', { activationEvents: ['onResolveRemoteAuthority:ssh'] });
  assert.equal(placeExtensions([remote], { affinity: { 'a.remote': 1 } }).hosts.length, 1);
  // The setting may hold anything.
  for (const affinity of [null, 'text', 3]) assert.equal(placeExtensions(all.slice(0, 2), { affinity }).hosts.length, 1);
  const many = Array.from({ length: 40 }, (_, i) => extension('a.n' + i));
  const wanted = Object.fromEntries(many.map((_, i) => ['a.n' + i, i + 1]));
  const { hosts } = placeExtensions(many, { affinity: wanted }, () => {});
  assert.equal(hosts.length, MOST + 1);
  assert.equal(hosts.flatMap(({ extensions }) => extensions).length, 40);
});

test('a handle or a name tells which host a call is for', () => {
  const owners = createOwners(), all = { every: true };
  assert.deepEqual([0, 5, SPAN, 3 * SPAN + 2, undefined, '7'].map(hostOf), [0, 0, 1, 3, 0, 0]);
  assert.deepEqual(route(owners, 'ExtHostLanguageFeatures', '$provideHover', [2 * SPAN + 4]), { host: 2 });
  assert.deepEqual(route(owners, 'ExtHostLanguageFeatures', '$provideHover', [4]), { host: 0 });
  assert.deepEqual(route(owners, 'ExtHostDocuments', '$acceptModelChanged', ['file:///a']), all);
  assert.deepEqual(route(owners, 'ExtHostTask', '$OnDidEndTask', [{}]), all);
  // News about one dialog of an extension only concern its host.
  assert.deepEqual(route(owners, 'ExtHostQuickOpen', '$onDidAccept', [SPAN]), { host: 1 });

  register(owners, 1, 'MainThreadCommands', '$registerCommand', ['a.run']);
  assert.deepEqual(route(owners, 'ExtHostCommands', '$executeContributedCommand', ['a.run', 1]), { host: 1 });
  // Another host may take over a name. Then the first one can't give it up any more.
  const undo = register(owners, 2, 'MainThreadCommands', '$registerCommand', ['a.run']);
  register(owners, 1, 'MainThreadCommands', '$unregisterCommand', ['a.run']);
  assert.deepEqual(route(owners, 'ExtHostCommands', '$executeContributedCommand', ['a.run']), { host: 2 });
  undo();
  assert.deepEqual(route(owners, 'ExtHostCommands', '$executeContributedCommand', ['a.run']), { host: 1 });

  // The page of a view belongs to the extension that shows it.
  register(owners, 1, 'MainThreadWebviewViews', '$registerWebviewViewProvider', [{}, 'a.view']);
  assert.deepEqual(route(owners, 'ExtHostWebviewViews', '$resolveWebviewView', ['page-1', 'a.view']), { host: 1 });
  assert.deepEqual(route(owners, 'ExtHostWebviews', '$onMessage', ['page-1', '{}']), { host: 1 });

  register(owners, 1, 'MainThreadTesting', '$registerTestController', ['a.tests']);
  assert.deepEqual(route(owners, 'ExtHostTesting', '$expandTest', ['a.tests\0first', 1]), { host: 1 });
  assert.deepEqual(route(owners, 'ExtHostTesting', '$runControllerTests', [[{ controllerId: 'other' }, { controllerId: 'a.tests' }]]),
    { split: [0, 1] });

  owners.leave(1);
  assert.deepEqual(route(owners, 'ExtHostCommands', '$executeContributedCommand', ['a.run']), { host: 0 });
});

test('the answers of all hosts become one', () => {
  const owners = createOwners();
  const { join } = route(owners, 'ExtHostFileSystemEventService', '$onWillRunFileOperation', [1, []]);
  assert.equal(join([undefined, undefined]), undefined);
  assert.deepEqual(join([{ edit: { edits: [1] }, extensionNames: ['A'] }, undefined, { edit: { edits: [2] }, extensionNames: ['B'] }]),
    { edit: { edits: [1, 2] }, extensionNames: ['A', 'B'] });
  const ports = route(owners, 'ExtHostTunnelService', '$providePortAttributes', [[1, SPAN + 1, 2], [80]]);
  assert.deepEqual([[...ports.groups], ports.join([[1], undefined, [2]])], [[[0, [1, 2]], [1, [SPAN + 1]]], [1, 2]]);
  assert.deepEqual(route(owners, 'ExtHostDocumentSaveParticipant', '$participateInSave', [{}, 1]).join([[true], undefined, [false]]), [true, false]);
});

test('no host turns off what another one still needs', () => {
  const filter = createFilter(), service = 'MainThreadTerminalService';
  assert.ok(filter.allows(0, service, '$startSendingDataEvents'));
  assert.ok(filter.allows(1, service, '$startSendingDataEvents'));
  assert.ok(!filter.allows(0, service, '$stopSendingDataEvents'));
  assert.ok(filter.allows(1, service, '$stopSendingDataEvents'));
  assert.ok(!filter.allows(1, service, '$registerProcessSupport'));
  assert.ok(filter.allows(0, service, '$registerProcessSupport'));
  assert.deepEqual(filter.debugTypes(0, ['node']), ['node']);
  assert.deepEqual(filter.debugTypes(1, ['web']), ['node', 'web']);
  filter.leave(1);
  assert.deepEqual(filter.debugTypes(0, ['node']), ['node']);
});
