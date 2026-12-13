import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const client = resolve('../examples/language-models/client');
const provider = resolve('../examples/language-models/provider');
const position = line => ({ line, character: 0 });

test('offline example completes a model and tool round trip on the live selection and buffer', async t => {
  const p = project(t);
  const h = await launch(t, p, client, provider);
  const doc = {
    type: 'document', path: p.path, languageId: 'javascript', active: true, dirty: true, version: 1,
    text: '// TODO outside\n\n// 🔧 FIXME parser\n// TODO tests TODO docs\n// fixme TODOish SOME_TODO',
    anchor: position(4), activePosition: position(2),
  };
  h.send(doc);
  h.command('gpui.countMarkers');
  assert.equal((await h.next('message')).text, '2 TODOs and 1 FIXME. First marker on line 3.');
  h.send({ ...doc, anchor: position(2) });
  h.command('gpui.countMarkers');
  assert.equal((await h.next('message')).text, '3 TODOs and 1 FIXME. First marker on line 1.');
  h.send({ ...doc, version: 2, text: 'done', anchor: position(0), activePosition: position(0) });
  h.command('gpui.countMarkers');
  assert.equal((await h.next('message')).text, 'No TODO or FIXME markers found.');
  await h.stop();
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
});

test('offline example explains missing providers and disabled tools', async t => {
  const p = project(t);
  const doc = {
    type: 'document', path: p.path, languageId: 'javascript', active: true, dirty: true, version: 1,
    text: '// TODO', anchor: position(0), activePosition: position(0),
  };
  const h = await launch(t, p, client);
  h.send(doc);
  h.command('gpui.countMarkers');
  assert.equal((await h.next('message')).text, 'Load the Offline Marker Provider extension.');
  await h.stop();

  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), '{"chat.extensionTools.enabled":false}');
  const disabled = await launch(t, p, client, provider);
  disabled.send(doc);
  disabled.command('gpui.countMarkers');
  assert.equal((await disabled.next('message')).text, 'Enable extension tools to count markers.');
  await disabled.stop();
});
