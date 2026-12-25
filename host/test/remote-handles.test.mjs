// The numbers that tell extension hosts apart, on their way to and from the
// extension host of another computer.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import ts from 'typescript';
import { source } from '../code-oss.mjs';
import { createHandles, places } from '../src/remote/handles.mjs';
import { OPEN_THERE } from '../src/restricted.mjs';

const { from, to, answer } = createHandles(5e8);

test('handles get the numbers of their host and lose them again', () => {
  assert.deepEqual(from('MainThreadLanguageFeatures', '$registerCodeLensSupport', [1, [], 2]), [500000001, [], 500000002]);
  assert.deepEqual(from('MainThreadLanguageFeatures', '$registerCodeLensSupport', [1, [], undefined]), [500000001, [], undefined]);
  assert.deepEqual(from('MainThreadWorkspace', '$startTextSearch', ['a', null, {}, 3]), ['a', null, {}, 500000003]);
  assert.deepEqual(to('ExtHostLanguageFeatures', '$provideHover', [500000007, {}, {}, { hover: 4 }]), [7, {}, {}, { hover: 4 }]);
  // Not every number is a handle.
  assert.deepEqual(to('ExtHostQuickOpen', '$onItemSelected', [2]), [2]);
  assert.deepEqual(from('MainThreadPower', '$getSystemIdleState', [60]), [60]);
  assert.deepEqual(from('MainThreadQuickOpen', '$createOrUpdate', [{ id: 1, type: 'quickPick' }]), [{ id: 500000001, type: 'quickPick' }]);
  assert.deepEqual(to('ExtHostSCM', '$setSelectedSourceControl', [undefined]), [undefined]);
});

test('names that are numbers belong to a host, too', () => {
  const name = (service, method, ...args) => from('MainThread' + service, method, args);
  assert.deepEqual(name('StatusBar', '$setEntry', '0', 'a'), ['500000000', 'a']);
  assert.deepEqual(name('StatusBar', '$setEntry', 'test.one.7', 'a'), ['test.one.7', 'a']);
  assert.deepEqual(to('ExtHostStatusBar', '$provideTooltip', ['500000000']), ['0']);
  assert.deepEqual(name('Diagnostics', '$clear', '_generated_diagnostic_collection_name_#4'), ['_generated_diagnostic_collection_name_#500000004']);
  assert.deepEqual(name('Diagnostics', '$clear', 'lint2'), ['lint2']);
  assert.deepEqual(name('TextEditors', '$trySetDecorations', '3', 'TextEditorDecorationType1', []), ['3', 'TextEditorDecorationType500000001', []]);
});

test('running debuggers keep the number that the workbench gave them', async () => {
  const tell = (method, ...args) => from('MainThreadDebugService', method, args), ask = (method, ...args) => to('ExtHostDebugService', method, args);
  assert.deepEqual(tell('$registerDebugConfigurationProvider', 'a', 1, true, true, false, 0), ['a', 1, true, true, false, 5e8]);
  assert.deepEqual(tell('$registerDebugAdapterDescriptorFactory', 'a', 2), ['a', 5e8 + 2]);
  assert.deepEqual(tell('$unregisterDebugConfigurationProvider', 1), [5e8 + 1]);
  assert.deepEqual(ask('$resolveDebugConfiguration', 5e8 + 1, undefined, {}), [1, undefined, {}]);
  for (const method of ['$acceptDAMessage', '$acceptDAError', '$acceptDAExit']) assert.deepEqual(tell(method, 3), [3]);
  for (const method of ['$startDASession', '$sendDAMessage', '$stopDASession']) assert.deepEqual(ask(method, 3), [3]);
  // The workbench learns these numbers from an answer.
  const [first] = await answer('ExtHostDebugService', '$provideDebugVisualizers', Promise.resolve([{ id: 4, name: 'Table' }]));
  assert.deepEqual(first, { id: 5e8 + 4, name: 'Table' });
  assert.deepEqual(ask('$executeDebugVisualizerCommand', first.id), [4]);
  assert.deepEqual(ask('$disposeDebugVisualizers', [first.id]), [[4]]);
  const item = await answer('ExtHostDebugService', '$getVisualizerTreeItem', Promise.resolve({ id: 0, label: 'a' }));
  assert.deepEqual(ask('$getVisualizerTreeItemChildren', 'tree', item.id), ['tree', 0]);
  assert.equal(await answer('ExtHostDebugService', '$getVisualizerTreeItem', Promise.resolve(undefined)), undefined);
  assert.equal(await answer('ExtHostTask', '$resolveTask', 7), 7);
});

test('commands get things that their host knows', () => {
  const run = (...args) => to('ExtHostCommands', '$executeContributedCommand', ['test.run', ...args]).slice(1);
  const first = 5e8, change = { $mid: 3, sourceControlHandle: first + 1, groupHandle: 2, handle: 3 };
  assert.deepEqual(run(change, [change], 5e8 + 1), [{ ...change, sourceControlHandle: 1 }, [{ ...change, sourceControlHandle: 1 }], 5e8 + 1]);
  assert.deepEqual(run({ $mid: 5, handle: first + 4 }), [{ $mid: 5, handle: 4 }]);
  const thread = { $mid: 7, commentControlHandle: first + 1, commentThreadHandle: 2 };
  assert.deepEqual(run({ $mid: 10, thread, commentUniqueId: 9 }), [{ $mid: 10, thread: { ...thread, commentControlHandle: 1 }, commentUniqueId: 9 }]);
  assert.equal(thread.commentControlHandle, first + 1);
});

test('the table fits the protocol of this version', () => {
  const file = join(resolve(import.meta.dirname, '..', source), 'src/vs/workbench/api/common/extHost.protocol.ts');
  const { statements } = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
  // Known together with the handle before it, or a number of the workbench.
  const others = ['commentThreadHandle', 'threadHandle', 'groupHandle', 'itemHandle', 'buttonHandle'];
  const same = ['MainThreadSCM.$updateGroup', 'MainThreadSCM.$updateGroupLabel', 'MainThreadSCM.$unregisterGroup', 'ExtHostSCM.$executeResourceCommand',
    'ExtHostQuickOpen.$onDidTriggerButton'];
  const watcher = ['MainThreadDataChannels.$acceptLinkPresentationProviderData', 'ExtHostDataChannels.$createLinkPresentationWatcher',
    'ExtHostDataChannels.$disposeLinkPresentationWatcher', 'ExtHostQuickOpen.$onItemSelected'];
  const wrong = [];
  for (const { name, members } of statements.filter(ts.isInterfaceDeclaration)) {
    const [, side, short] = /^(MainThread|ExtHost)(\w+)Shape$/.exec(name.text) ?? [];
    if (!short || !OPEN_THERE.has('MainThread' + short)) continue;
    for (const { name: { text: method }, parameters } of members.filter(ts.isMethodSignature)) {
      const found = parameters.flatMap(({ name: { text }, type }, i) => {
        const kind = type?.getText() ?? '';
        const call = `${side}${short}.${method}`;
        const isHandle = /handle$|^(instance|sessionId)$/i.test(text) || (method === '$dispose' && short === 'QuickOpen')
          || /TextSearch/.test(method) && text === 'requestId';
        const isOther = others.includes(text) || (same.includes(call) && i) || (watcher.includes(call) && !i);
        return /^number( \| undefined)?$/.test(kind) && isHandle && !isOther ? [i] : [];
      });
      const known = (places(side + short, method) ?? []).filter(i => /^number\b/.test(parameters[i]?.type?.getText() ?? ''));
      if (found.join() !== known.join()) wrong.push(`${side}${short}.${method}: ${found} and not ${known}`);
    }
  }
  assert.deepEqual(wrong, []);
});
