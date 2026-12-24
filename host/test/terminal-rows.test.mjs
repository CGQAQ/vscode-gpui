import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const activate = () => {
  const { commands, window } = require('vscode');
  const nameOf = terminal => window.terminals.includes(terminal) ? terminal.name : null;
  commands.registerCommand('shells.tell', (one, all) => window.showInformationMessage(JSON.stringify([nameOf(one), all.map(nameOf)])));
  window.createTerminal('mine');
};

test('extensions have entries in the menus of terminals and their tabs', async t => {
  const p = project(t), extension = join(p.dir, 'shells');
  mkdirSync(extension);
  const tell = when => ({ command: 'shells.tell', when });
  writeFileSync(join(extension, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'shells', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './extension.cjs', activationEvents: ['*'],
    contributes: { commands: [{ command: 'shells.tell', title: 'Tell' }], menus: {
      'terminal/context': [tell('terminalTextSelected && terminalShellType == bash')],
      'terminal/title/context': [tell('terminalTabsSingularSelection || terminalCount > 2')],
    } },
  }));
  writeFileSync(join(extension, 'extension.cjs'), 'exports.activate = ' + activate);
  const h = await launch(t, p, extension);
  let mine;
  while (!mine) {
    const { event } = await h.next('terminal');
    if (event.op === 'open') mine = { id: event.id, own: false };
  }
  const shell = { id: 7, own: true };
  h.send({ type: 'terminal', op: 'shellOpened', ...shell, name: 'bash', path: '/bin/bash', args: [], cwd: null, shell: 'bash', pid: 70, secret: 'x', rows: 20, columns: 80 });
  const ask = async (place, target) => {
    h.send({ type: 'rowMenu', id: 3, place, target });
    return (await h.next('rowMenu')).items.map(item => item.id);
  };
  const tab = 'terminal/title/context';
  const known = { terminalTextSelected: true, terminalShellType: 'bash', terminalTabsSingularSelection: false, terminalCount: 3 };
  assert.deepEqual(await ask('terminal/context', { terminals: [shell], known }), ['shells.tell']);
  assert.deepEqual(await ask('terminal/context', { terminals: [shell], known: { ...known, terminalTextSelected: false } }), []);
  assert.deepEqual(await ask(tab, { terminals: [shell], known: { ...known, terminalCount: 2 } }), []);
  // A terminal that extensions don't know, such as that of a debugger.
  assert.deepEqual(await ask(tab, { terminals: [], known }), []);
  const run = target => h.send({ type: 'rowCommand', place: tab, command: 'shells.tell', target });
  run({ terminals: [mine, shell], known });
  assert.deepEqual(await h.message(), ['mine', ['mine', 'bash']]);
  run({ terminals: [shell], known });
  assert.deepEqual(await h.message(), ['bash', ['bash']]);
  await h.stop();
});
