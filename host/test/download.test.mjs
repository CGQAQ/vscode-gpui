import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileUri, project, launch } from './helpers.mjs';

const secret = /private-(?:body|query|error|path|user|pass)/;
const remote = name => 'https://example.invalid/' + name + '/private-path?private-query=1#hidden';
async function setup(t, ...extensions) {
  const p = project(t);
  const temp = join(p.dir, 'temp');
  mkdirSync(temp);
  p.env = { TMPDIR: temp, TEMP: temp, TMP: temp, CODE_GPUI_TEST_PROXY: 'MainThreadDownloadService',
    HTTPS_PROXY: '', HTTP_PROXY: '', https_proxy: '', http_proxy: '', NO_PROXY: '*', no_proxy: '' };
  p.preload = './test/download-probe.mjs';
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'downloads', version: '1.0.0', engines: { vscode: '^1.90.0' },
    activationEvents: ['onCommand:test.download'], main: './download.cjs',
  }));
  writeFileSync(join(p.dir, 'download.cjs'), `
    const v = require('vscode');
    const id = '_workbench.downloadResource';
    const send = value => v.window.showInformationMessage(JSON.stringify(value));
    exports.activate = () => v.commands.registerCommand('test.download', async (source, target) => {
      if (!globalThis.offlineDownload || globalThis.__vscodeOriginalFetch !== globalThis.offlineDownload) {
        throw new Error('Download fixture requires offline transport');
      }
      if (!source) return send([(await v.commands.getCommands()).includes(id), (await v.commands.getCommands(true)).includes(id)]);
      globalThis.startedDownload = () => send('started');
      try {
        // The public command picks its own destination. Only the destination
        // validation tests call the actor directly with an explicit target.
        const uri = v.Uri.parse(source);
        const result = target ? await globalThis.testProxy.$download(uri, v.Uri.file(target))
          : await v.commands.executeCommand(id, uri);
        return send({ path: result?.fsPath, attempts: globalThis.downloadAttempts });
      } catch (error) { return send({ error: error.message, attempts: globalThis.downloadAttempts }); }
    });
  `);
  const h = await launch(t, p, p.dir, ...extensions);
  const run = (...args) => h.send({ type: 'command', id: 'test.download', args });
  async function approve() {
    const question = await h.next('modalMessage');
    assert.doesNotMatch(JSON.stringify(question), secret);
    h.result(question, question.buttons.find(b => b.label === 'Allow Once').handle);
    return question;
  }
  async function stop() {
    const log = await h.stop(/(?:DownloadError|Error): (?:Temporary download capacity|Download|Unable to download|Expected a local file|Downloads require|The download|The source)[^\n]*/g);
    assert.doesNotMatch(log, secret);
  }
  return { h, p, temp, run, approve, stop };
}

test('the pinned command returns a private temporary binary file only after approval and removes it on shutdown', async t => {
  const { h, temp, run, approve, stop } = await setup(t);
  run();
  assert.deepEqual(await h.message(), [true, false]);
  run(remote('ok'));
  const prompt = await h.next('modalMessage');
  assert.match(prompt.detail, /https:\/\/example.invalid/);
  assert.doesNotMatch(JSON.stringify(prompt), secret);
  assert.deepEqual(readdirSync(temp), []);
  h.result(prompt, undefined, false);
  const refusal = await h.message();
  assert.match(refusal.error, /cancelled/);
  assert.equal(refusal.attempts, 0);
  run(remote('ok'));
  await approve();
  const { path, attempts } = await h.message();
  assert.equal(dirname(path), temp);
  assert.equal(attempts, 1);
  assert.deepEqual([...readFileSync(path)], [0, 255, 13, 10]);
  if (process.platform !== 'win32') assert.equal(statSync(path).mode & 0o777, 0o600);
  await stop();
  assert.ok(!existsSync(path));
});

test('download slots limit retained files and can be reused after moving a result', async t => {
  const { h, p, temp, run, approve, stop } = await setup(t);
  let path;
  for (let i = 0; i < 16; i++) {
    run(remote('ok'));
    await approve();
    path = (await h.message()).path;
    assert.ok(existsSync(path));
  }
  run(remote('ok'));
  assert.match((await h.message()).error, /capacity/);
  const moved = join(p.dir, 'retained');
  renameSync(path, moved);
  run(remote('ok'));
  await approve();
  assert.ok(existsSync((await h.message()).path));
  await stop();
  assert.ok(existsSync(moved));
  assert.deepEqual(readdirSync(temp), []);
});

test('trusted local copies pin source identity and preserve user replacements during cleanup', async t => {
  const { p, h, run, approve, stop } = await setup(t);
  run(fileUri(p.path));
  assert.ok((await approve()).detail.includes(p.path));
  const first = await h.message();
  assert.equal(first.attempts, 0);
  assert.equal(readFileSync(first.path, 'utf8'), 'source');
  renameSync(first.path, join(p.dir, 'moved'));
  writeFileSync(first.path, 'replacement');
  run(fileUri(p.path));
  const consent = await h.next('modalMessage');
  renameSync(p.path, join(p.root, 'old'));
  writeFileSync(p.path, 'swapped');
  h.result(consent, 1);
  assert.match((await h.message()).error, /changed/);
  run(fileUri(join(p.dir, 'moved')));
  assert.match((await h.message()).error, /trusted/);
  await stop();
  assert.equal(readFileSync(first.path, 'utf8'), 'replacement');
});

test('reject unsupported URLs, arbitrary targets and existing files without sending a request', async t => {
  const { h, p, temp, run, approve, stop } = await setup(t);
  for (const source of ['https://private-user:private-pass@example.invalid/', 'http://example.invalid',
    'command:run', 'data:text/plain,private-body', 'vscode-remote://host/file', 'file://server/share/file']) {
    run(source);
    const result = await h.message();
    assert.ok(result.error && result.attempts === 0);
    assert.doesNotMatch(result.error, secret);
  }
  for (const target of [join(p.root, randomUUID()), join(temp, 'bad-name')]) {
    run(remote('ok'), target);
    assert.match((await h.message()).error, /destination/);
    assert.ok(!existsSync(target));
  }
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  const collision = join(temp, randomUUID());
  writeFileSync(collision, 'existing');
  run(remote('ok'), collision);
  await approve();
  const result = await h.message();
  assert.ok(result.error && result.attempts === 0);
  await stop();
  assert.equal(readFileSync(collision, 'utf8'), 'existing');
});

test('failed, redirected, oversized and cancelled transfers remove partial files and redact errors', async t => {
  const { h, temp, run, approve, stop } = await setup(t);
  let count = 0;
  for (const name of ['failure', 'status', 'redirect', 'truncated', 'oversized', 'overflow', 'wait']) {
    run(remote(name));
    await approve();
    const progress = await h.next('progress');
    assert.ok(progress.cancellable && !progress.done);
    if (name === 'wait') {
      assert.equal(await h.message(), 'started');
      h.send({ type: 'cancelProgress', id: progress.id });
    }
    const result = await h.message();
    assert.ok(result.error);
    assert.equal(result.attempts, ++count);
    if (name === 'wait') assert.match(result.error, /cancelled/);
    if (name === 'truncated') assert.match(result.error, /size mismatch/);
    if (name === 'overflow') assert.match(result.error, /16 MiB/);
    assert.doesNotMatch(JSON.stringify(result), secret);
    assert.ok((await h.next('progress')).done);
    assert.deepEqual(readdirSync(temp), []);
  }
  await stop();
});

test('disconnect aborts a stalled stream and removes the unfinished file', async t => {
  const { h, temp, run, approve, stop } = await setup(t);
  run(remote('wait'));
  await approve();
  assert.equal(await h.message(), 'started');
  assert.equal(readdirSync(temp).length, 1);
  await stop();
  assert.deepEqual(readdirSync(temp), []);
});

test('concurrent profile operations and downloads have independent progress and cancellation', async t => {
  const { h, run, approve, stop } = await setup(t, 'test/profiles-fixture');
  run(remote('wait'));
  await approve();
  assert.equal(await h.message(), 'started');
  const transfer = await h.next('progress');
  h.command('workbench.profiles.actions.importProfile');
  const pick = await h.next('pick');
  h.result(pick, pick.items.find(item => item.label === 'Test Profiles').handle);
  h.result(await h.next('pick'), 'wait');
  const consent = await h.next('modalMessage');
  h.result(consent, consent.buttons[0].handle);
  assert.equal(await h.message(), 'waiting');
  const profile = await h.next('progress');
  assert.notEqual(transfer.id, profile.id);
  h.send({ type: 'cancelProgress', id: transfer.id });
  assert.match((await h.message()).error, /cancelled/);
  assert.equal((await h.next('progress')).id, transfer.id);
  h.send({ type: 'cancelProgress', id: profile.id });
  assert.equal(await h.message(), 'canceled');
  assert.equal((await h.next('progress')).id, profile.id);
  await stop();
});
