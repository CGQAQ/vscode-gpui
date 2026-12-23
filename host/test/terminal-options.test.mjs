import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('terminal settings have the defaults of VS Code', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'terminal-options', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  const right = { darwin: 'selectWord', win32: 'copyPaste' }[process.platform] ?? 'default';
  const expected = {
    copyOnSelection: false, rightClickBehavior: right, middleClickBehavior: 'default', altClickMovesCursor: true,
    wordSeparators: ' ()[]{}\',"`─‘’“”|', enableMultiLinePasteWarning: 'auto', ignoreBracketedPasteMode: false,
    commandsToSkipShell: [], sendKeybindingsToShell: false, allowChords: true, macOptionIsMeta: false,
    macOptionClickForcesSelection: false, letterSpacing: 0, minimumContrastRatio: 4.5, cursorStyle: 'block',
    cursorStyleInactive: 'outline', cursorWidth: 1, cursorBlinking: false, scrollback: 1000, enableVisualBell: false,
    bellDuration: 1000,
  };
  writeFileSync(join(p.dir, 'test.cjs'), `const v = require('vscode');
exports.activate = () => {
  const settings = v.workspace.getConfiguration('terminal.integrated');
  const values = ${JSON.stringify(Object.keys(expected))}.map(name => [name, settings.inspect(name).defaultValue]);
  v.window.showInformationMessage(JSON.stringify(Object.fromEntries(values)));
};`);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), expected);
  await h.stop();
});
