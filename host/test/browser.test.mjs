import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

test('single-file browser entry with vscode, fetch, classic worker and desktop commands', async t => {
  const p = project(t);
  const root = join(p.dir, 'browser');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'browser', version: '1.0.0', engines: { vscode: '^1.90.0' },
    browser: './extension', contributes: { commands: [{ command: 'browser.test', title: 'Run' }] },
  }));
  writeFileSync(join(root, 'data.txt'), 'world');
  writeFileSync(join(p.dir, 'outside.txt'), 'outside');
  writeFileSync(join(root, 'worker.js'), "self.onmessage = event => self.postMessage(event.data.toUpperCase())");
  writeFileSync(join(root, 'extension.js'), `
    const v = require('vscode');
    exports.activate = context => {
      context.subscriptions.push(v.commands.registerCommand('browser.test', async () => {
        const uri = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, 'test.js');
        const data = new TextDecoder().decode(await v.workspace.fs.readFile(uri));
        const worker = new Worker(v.Uri.joinPath(context.extensionUri, 'worker.js').toString());
        const result = new Promise((resolve, reject) => {
          worker.onmessage = event => resolve(event.data);
          worker.onerror = event => reject(event.error);
        });
        worker.postMessage(data);
        let denied = false;
        try { require('node:fs'); } catch { denied = true; }
        let outside = 'read';
        try { await fetch('../outside.txt'); } catch (error) { outside = error.message; }
        const message = [context.extension.id, self === globalThis, typeof process, denied,
          await (await fetch('data.txt')).text(), await result, outside];
        worker.terminate();
        await v.window.showInformationMessage(JSON.stringify(message));
      }));
    };
  `);
  const h = await launch(t, p, root, 'test/fixture');
  h.command('browser.test');
  assert.deepEqual(await h.message(), ['local.browser', true, 'undefined', true, 'world', 'SOURCE', 'Resource outside extension']);
  h.command('test.panel');
  assert.equal((await h.next('panel')).type, 'panel');
  await h.stop();
});
