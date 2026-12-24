import assert from 'node:assert/strict';
import test from 'node:test';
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
