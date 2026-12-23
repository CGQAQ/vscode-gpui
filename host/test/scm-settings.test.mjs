import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function run(t, p, activate) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'scm-settings', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return launch(t, p, p.dir);
}

test('settings of changed lines have the defaults of VS Code', async t => {
  const h = await run(t, project(t), async () => {
    const { diffDecorations, ...rest } = v.workspace.getConfiguration('scm');
    const names = Object.keys(rest).filter(name => name.startsWith('diffDecorations'));
    const defaults = Object.fromEntries(names.map(name => [name, v.workspace.getConfiguration('scm').inspect(name).defaultValue]));
    await v.window.showInformationMessage(JSON.stringify({ diffDecorations, ...defaults }));
  });
  assert.deepEqual(await h.message(), {
    diffDecorations: 'all', diffDecorationsGutterWidth: 3, diffDecorationsGutterVisibility: 'always',
    diffDecorationsGutterAction: 'diff', diffDecorationsGutterPattern: { added: false, modified: true },
    diffDecorationsIgnoreTrimWhitespace: 'false',
  });
  await h.stop();
});

test('extensions find and run the commands of the comparison below changed lines', async t => {
  const h = await run(t, project(t), async () => {
    const ids = ['editor.action.dirtydiff.next', 'editor.action.dirtydiff.previous', 'closeQuickDiff', 'toggleQuickDiffWidgetFocus'];
    const all = await v.commands.getCommands(true);
    await v.window.showInformationMessage(JSON.stringify(ids.map(id => all.includes(id))));
    for (const id of ids) await v.commands.executeCommand(id);
    await v.window.showInformationMessage(JSON.stringify('done'));
  });
  assert.deepEqual(await h.message(), [true, true, true, true]);
  const ids = ['editor.action.dirtydiff.next', 'editor.action.dirtydiff.previous', 'closeQuickDiff', 'toggleQuickDiffWidgetFocus'];
  for (const id of ids) {
    const request = await h.next('nativeCommand');
    assert.equal(request.id, id);
    h.result(request, null);
  }
  assert.equal(await h.message(), 'done');
  await h.stop();
});
