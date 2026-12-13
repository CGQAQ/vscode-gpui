import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/editor-terminal-fixture');
async function next(host, op) {
  const { event } = await host.next('terminal');
  assert.equal(event.op, op);
  return event;
}

test('TerminalLocation and terminal editor options retain Code OSS columns and focus', async t => {
  const host = await launch(t, project(t), fixture);
  let previous;
  for (const [mode, editor] of [
    ['editor', { preserveFocus: false }],
    ['child', undefined],
    ['second', { column: 1, preserveFocus: false }],
    ['beside', { column: -2, preserveFocus: true }],
    ['panel', undefined],
  ]) {
    host.send({ type: 'command', id: 'editorPty.open', args: [mode] });
    const opened = await next(host, 'open');
    assert.equal(opened.custom, true);
    assert.deepEqual(opened.editor, editor);
    assert.equal(opened.parentId, mode === 'child' ? previous : undefined);
    assert.match((await next(host, 'data')).text, /Fixture ready/);
    previous = opened.id;
  }
  await host.stop();
});

test('real TabInputTerminal and PTY events survive a panel move until disposal', async t => {
  const host = await launch(t, project(t), fixture);
  host.command('editorPty.open');
  const { id } = await next(host, 'open');
  await next(host, 'data');
  host.send({ type: 'tabs', active: 0, tabs: [{ kind: 'terminal', id: 'terminal:1', title: 'Fixture PTY' }] });
  host.send({ type: 'terminal', op: 'select', id });
  host.command('editorPty.inspect');
  assert.deepEqual(await host.message(), { editor: true, active: true, closed: 0 });
  host.command('editorPty.hide');
  assert.equal((await next(host, 'hide')).id, id);
  host.command('editorPty.show');
  assert.equal((await next(host, 'show')).id, id);
  host.send({ type: 'tabs', active: -1, tabs: [] });
  host.send({ type: 'terminal', op: 'input', id, text: 'm' });
  assert.equal((await next(host, 'title')).name, 'Moved PTY');
  assert.match((await next(host, 'data')).text, /typed m/);
  host.command('editorPty.inspect');
  assert.deepEqual(await host.message(), { editor: false, active: true, closed: 0 });
  host.command('editorPty.dispose');
  assert.equal((await next(host, 'close')).id, id);
  host.command('editorPty.inspect');
  assert.deepEqual(await host.message(), { editor: false, active: false, closed: 1 });
  await host.stop();
});
