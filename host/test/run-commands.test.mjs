import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';
import { runCommands } from '../src/run-commands.mjs';

async function run(arg, fails) {
  const ran = [], said = [];
  await runCommands(arg, {
    async execute(id, args) {
      await null;
      if (id === fails) throw new Error(id + ' failed');
      ran.push([id, ...args]);
    },
    message: (level, text) => said.push([level, text]),
  });
  return { ran, said };
}

test('several commands run in their order with their arguments', async () => {
  const { ran, said } = await run({ commands: ['a', { command: 'b', args: { c: 1 } }, { command: 'd', args: [1, [2]] }] });
  assert.deepEqual(ran, [['a'], ['b', { c: 1 }], ['d', 1, [2]]]);
  assert.deepEqual(said, []);
});

test('the first command that fails ends the list', async () => {
  const { ran, said } = await run({ commands: ['a', 'b', 'c'] }, 'b');
  assert.deepEqual(ran, [['a']]);
  assert.deepEqual(said, [['error', 'b failed']]);
});

test('a list without commands or with something else says so', async () => {
  for (const arg of [undefined, null, [], { commands: 'a' }, { commands: [1] }, { commands: [{ args: 1 }] }, { commands: [null] }]) {
    const { ran, said } = await run(arg);
    assert.deepEqual(ran, []);
    assert.match(said[0][1], /incorrect type/);
    assert.equal(said[0][0], 'error');
  }
  assert.deepEqual((await run({ commands: [] })).said.map(([level]) => level), ['warn']);
});

test('a command waits for an extension that is just starting', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'late', publisher: 'test', version: '1.0.0', engines: { vscode: '*' }, main: './extension.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'extension.cjs'), `
    const { commands, window } = require('vscode');
    const wait = () => new Promise(resolve => setTimeout(resolve, 700));
    exports.activate = async () => {
      await wait();
      commands.registerCommand('late.first', () => window.showInformationMessage('first'));
      await wait();
      window.showInformationMessage('started');
      commands.executeCommand('late.nowhere').catch(error => window.showInformationMessage(error.message));
    };
  `);
  const h = await launch(t, p, p.dir);
  // This one is there before the extension has started completely.
  h.command('late.first');
  assert.equal((await h.next('message')).text, 'first');
  assert.equal((await h.next('message')).text, 'started');
  assert.equal((await h.next('message')).text, "command 'late.nowhere' not found");
  await h.stop();
});
