import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

test('contributed file, filename, glob and first-line matches activate providers and allow changing the language', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), '{"files.associations":{"custom.demo":"rust"}}');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'mode', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'mode.cjs',
    contributes: { languages: [{ id: 'demo', extensions: ['.demo'], filenames: ['Demofile'],
      filenamePatterns: ['*.demo-config'], firstLine: '#!demo' }] },
  }));
  writeFileSync(join(p.dir, 'mode.cjs'), `
    const v = require('vscode');
    exports.activate = () => {
      v.commands.registerCommand('mode.change', async () => {
        const doc = await v.languages.setTextDocumentLanguage(v.window.activeTextEditor.document, 'python');
        return v.window.showInformationMessage(JSON.stringify(doc.languageId));
      });
      v.window.showInformationMessage(JSON.stringify('activated'));
    };
  `);
  const h = await launch(t, p, p.dir);
  assert.ok(h.ready.languages.includes('demo'));
  for (const [name, text, id] of [
    ['file.demo','a','demo'], ['Demofile','b','demo'], ['settings.demo-config','c','demo'],
    ['script','#!demo','demo'], ['custom.demo','d','rust'],
  ]) {
    const path = join(p.root, name);
    h.send({ type: 'document', path, text, languageId: 'plaintext', active: true, dirty: false, version: 1 });
    const event = await h.next('mode');
    assert.equal(event.languageId, id, name);
  }
  assert.equal(await h.message(), 'activated');
  h.command('mode.change');
  assert.equal((await h.next('mode')).languageId, 'python');
  assert.equal(await h.message(), 'python');
  await h.stop();
});
