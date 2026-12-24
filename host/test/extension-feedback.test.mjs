import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t, action) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'feedback', version: '1.0.0', engines: { vscode: '^1.150.0' },
    activationEvents: ['onCommand:fixture.run'], main: 'extension.cjs',
  }));
  writeFileSync(join(p.dir, 'extension.cjs'), `
    const v = require('vscode');
    exports.activate = context => {
      const run = ${action.toString()};
      context.subscriptions.push(v.commands.registerCommand('fixture.run', () => run(v)));
    };
  `);
  const h = await launch(t, p, p.dir);
  h.command('fixture.run');
  return h;
}

test('problems tell their collection, code, tags and related places', async t => {
  const h = await fixture(t, async v => {
    const uri = v.workspace.workspaceFolders[0].uri;
    const range = new v.Range(1, 2, 1, 5);
    const list = v.languages.createDiagnosticCollection('checks');
    const [linked, plain] = ['Linked', 'Plain'].map(label => new v.Diagnostic(range, label, v.DiagnosticSeverity.Warning));
    linked.code = { value: 'E1', target: v.Uri.parse('https://example.com/E1?a=1') };
    linked.source = 'lint';
    linked.tags = [v.DiagnosticTag.Unnecessary];
    linked.relatedInformation = [
      new v.DiagnosticRelatedInformation(new v.Location(v.Uri.joinPath(uri, 'other.txt'), range), 'Seen here'),
      new v.DiagnosticRelatedInformation(new v.Location(v.Uri.parse('memo:/note.txt'), range), 'And here'),
    ];
    plain.code = 7;
    list.set(v.Uri.joinPath(uri, 'a.txt'), [linked, plain]);
  });
  const { items: [linked, plain] } = await h.next('diagnostics');
  assert.equal(linked.owner, plain.owner);
  assert.deepEqual(linked.code, { value: 'E1', target: 'https://example.com/E1?a=1' });
  assert.deepEqual([linked.source, linked.tags, linked.severity], ['lint', [1], 'warn']);
  const place = { line: 1, character: 2, endLine: 1, endCharacter: 5 };
  const [file, memo] = linked.related;
  assert.deepEqual(file, { path: join(linked.path, '..', 'other.txt'), local: true, message: 'Seen here', ...place });
  assert.deepEqual(memo, { path: '/note.txt', local: false, message: 'And here', ...place });
  assert.deepEqual(plain.code, { value: '7' });
  assert.equal(plain.related, undefined);
  await h.stop();
});

test('settings of the Problems view have the defaults of VS Code', async t => {
  const h = await fixture(t, async v => {
    const config = v.workspace.getConfiguration('problems');
    const keys = ['defaultViewMode', 'autoReveal', 'sortOrder', 'showCurrentInStatus', 'visibility'];
    await v.window.showInformationMessage(JSON.stringify(keys.map(key => config.inspect(key).defaultValue)));
  });
  assert.deepEqual(await h.message(), ['tree', true, 'severity', false, true]);
  await h.stop();
});

test('clear and dispose remove only the owning diagnostic collection across all affected files', async t => {
  const h = await fixture(t, async v => {
    const first = v.languages.createDiagnosticCollection('first');
    const other = v.languages.createDiagnosticCollection('other');
    const diagnostic = label => new v.Diagnostic(new v.Range(0, 0, 0, 1), label);
    const uri = v.workspace.workspaceFolders[0].uri;
    const a = v.Uri.joinPath(uri, 'test.js'), b = v.Uri.joinPath(uri, 'second.js');
    first.set([[a, [diagnostic('a')]], [b, [diagnostic('b')]]]);
    other.set(a, [diagnostic('retained')]);
    first.clear();
    const remaining = v.languages.getDiagnostics(a).map(item => item.message);
    other.dispose();
    first.dispose();
    v.window.showInformationMessage(JSON.stringify([remaining, v.languages.getDiagnostics(a).length]));
  });
  const issues = async () => (await h.next('diagnostics')).items.map(item => item.message).sort();
  assert.deepEqual(await issues(), ['a', 'b']);
  assert.deepEqual(await issues(), ['a', 'b', 'retained']);
  assert.deepEqual(await issues(), ['retained']);
  assert.deepEqual(await issues(), []);
  assert.deepEqual(await h.message(), [['retained'], 0]);
  await h.stop();
});

test('a rejected quick pick item promise leaves no stale picker and a later selection succeeds', async t => {
  const h = await fixture(t, async v => {
    let error;
    try {
      await v.window.showQuickPick(Promise.reject(new Error('failed to load candidates')));
    } catch (err) { error = err.message; }
    const choice = await v.window.showQuickPick(['retry']);
    v.window.showInformationMessage(JSON.stringify([error, choice]));
  });
  // It is open while its rows are on their way.
  const failed = await h.next('pick');
  assert.deepEqual(failed.items, []);
  assert.equal((await h.next('closeQuickInput')).session, failed.options.live.session);
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(item => item.label), ['retry']);
  h.result(picker, picker.items[0].handle);
  assert.deepEqual(await h.message(), ['failed to load candidates', 'retry']);
  assert.ok(!h.pendingTypes().includes('pick'));
  await h.stop();
});

test('a throwing extension event listener is reported and later listeners still run', async t => {
  const h = await fixture(t, async v => {
    const emitter = new v.EventEmitter();
    let received = false;
    emitter.event(() => { throw new Error('fixture listener failed'); });
    emitter.event(() => { received = true; });
    emitter.fire();
    emitter.dispose();
    v.window.showInformationMessage(JSON.stringify(received));
  });
  assert.equal((await h.next('error')).text, 'local.feedback: fixture listener failed');
  assert.equal(await h.message(), true);
  await h.stop(/Error: (?:local.feedback: )?fixture listener failed/g);
});

test('a listener failure with no extension stack still reaches the user', async t => {
  const h = await fixture(t, async v => {
    const emitter = new v.EventEmitter();
    emitter.event(() => { throw 'unattributed listener failure'; });
    emitter.fire();
    emitter.dispose();
  });
  assert.equal((await h.next('error')).text, 'unattributed listener failure');
  await h.stop();
});
