import assert from 'node:assert/strict';
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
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

function browserFixture(t, manifest, files) {
  const p = project(t);
  const root = join(p.dir, 'browser');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'browser', version: '1.0.0', engines: { vscode: '^1.90.0' },
    contributes: { commands: [{ command: 'browser.test', title: 'Run' }] }, ...manifest,
  }));
  for (const [name, source] of Object.entries(files)) writeFileSync(join(root, name), source);
  return { p, root };
}

test('browser ESM shares vscode, supports cycles, concurrent dynamic imports and module workers', async t => {
  const { p, root } = browserFixture(t, { type: 'module', browser: './extension.js' }, {
    'extension.js': `
      import vscode, { commands } from 'vscode';
      import { data } from './helper.js';
      export function format(s) { return s.toUpperCase(); }
      const [a, b] = await Promise.all([import('./chunk.js'), import('./chunk.js')]);
      export function activate(context) {
        context.subscriptions.push(commands.registerCommand('browser.test', async () => {
          const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module', name: 'test' });
          const result = new Promise((resolve, reject) => {
            worker.addEventListener('message', event => resolve(event.data));
            worker.onerror = event => reject(event.error);
          });
          const { port1, port2 } = new MessageChannel();
          worker.postMessage(data(), { transfer: [port2] });
          port1.postMessage('received');
          const message = [context.extension.id, commands === vscode.commands, a === b, a.runs, await result];
          port1.close();
          await vscode.window.showInformationMessage(JSON.stringify(message));
        }));
      }
    `,
    'helper.js': "import { format } from './extension.js'; export const data = () => format('hello');",
    'chunk.js': 'await Promise.resolve(); export const runs = self.runs = (self.runs ?? 0) + 1;',
    'worker.js': `
      import { runs } from './chunk.js';
      const asset = await (await fetch('./data.txt')).text();
      await new Promise(resolve => setTimeout(resolve, 20));
      self.onmessage = ({ data, ports }) => {
        ports[0].onmessage = event => {
          postMessage([name, self === globalThis, typeof process, typeof require, data, runs, asset, event.data]);
          close();
        };
      };
    `,
    'data.txt': 'world',
  });
  const h = await launch(t, p, root);
  h.command('browser.test');
  assert.deepEqual(await h.message(), [
    'local.browser', true, true, 1, ['test', true, 'undefined', 'undefined', 'HELLO', 1, 'world', 'received'],
  ]);
  await h.stop();
});

test('classic scripts, dynamic import, worker error delivery and extension-local resource checks', async t => {
  const { p, root } = browserFixture(t, { browser: './extension.cjs' }, {
    'extension.cjs': `
      const vscode = require('vscode');
      importScripts('./helper.js');
      exports.activate = context => {
        context.subscriptions.push(vscode.commands.registerCommand('browser.test', async () => {
          const rejected = async action => {
            try { await action(); return 'allowed'; } catch (error) { return error.message; }
          };
          const denied = await Promise.all([
            rejected(() => import('node:fs')),
            rejected(() => import('../outside.mjs')),
            rejected(() => importScripts('../outside.mjs')),
            rejected(() => new Worker('../outside.mjs')),
          ]);
          const worker = new Worker('./worker.js');
          const message = new Promise((resolve, reject) => {
            worker.onmessage = event => resolve(event.data);
            worker.onerror = event => reject(event.error);
          });
          worker.postMessage((await import('./chunk.mjs')).value);
          const failed = new Worker('./failed.js', { type: 'module' });
          const error = new Promise(resolve => failed.onerror = event => resolve(event.message));
          await vscode.window.showInformationMessage(JSON.stringify([helper, await message, await error, denied]));
        }));
      };
    `,
    'chunk.mjs': 'export const value = 5;',
    'worker.js': `
      importScripts('./helper.js');
      onmessage = event => {
        let denied;
        try { importScripts('../outside.mjs'); } catch (error) { denied = error.message; }
        postMessage([helper + event.data, denied]);
        close();
      };
    `,
    'failed.js': "import 'node:fs';",
    'helper.js': 'self.helper = 7;',
  });
  writeFileSync(join(p.dir, 'outside.mjs'), 'self.helper = 12;');
  const h = await launch(t, p, root);
  h.command('browser.test');
  const outside = 'Resource outside extension';
  const unsupported = 'Unsupported browser module: node:fs';
  assert.deepEqual(await h.message(), [7, [12, outside], unsupported, [unsupported, outside, outside, outside]]);
  await h.stop();
});

test('browser assets, imports and worker entry points reject links outside the extension', async t => {
  const { p, root } = browserFixture(t, { browser: './extension.mjs' }, {
    'extension.mjs': `
      import * as vscode from 'vscode';
      export function activate(context) {
        context.subscriptions.push(vscode.commands.registerCommand('browser.test', async () => {
          const path = './link/outside.js';
          const worker = new Worker(path);
          const failed = new Promise(resolve => {
            worker.onerror = event => resolve(event.message);
            worker.onmessage = () => resolve('allowed');
          });
          const results = await Promise.all([
            fetch(path).then(() => 'allowed', e => e.message),
            import(path).then(() => 'allowed', e => e.message),
            failed,
          ]);
          await vscode.window.showInformationMessage(JSON.stringify(results));
        }));
      }
    `,
  });
  const outside = join(p.dir, 'outside');
  mkdirSync(outside);
  writeFileSync(join(outside, 'outside.js'), "if (self.postMessage) postMessage('allowed');");
  symlinkSync(outside, join(root, 'link'), process.platform === 'win32' ? 'junction' : 'dir');
  const h = await launch(t, p, root);
  h.command('browser.test');
  assert.deepEqual(await h.message(), Array(3).fill('Resource outside extension'));
  await h.stop();
});

test('browser worker example counts a Unicode selection from a live editor', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('../examples/browser-worker'));
  h.send({ type: 'document', path: p.path, languageId: 'plaintext', text: 'before café 😀 hello after',
    active: true, dirty: true, version: 1, anchor: { line: 0, character: 7 }, activePosition: { line: 0, character: 20 } });
  h.command('gpui.countWords');
  assert.equal((await h.next('message')).text, '2 words');
  await h.stop();
});
