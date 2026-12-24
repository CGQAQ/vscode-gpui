import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { editor, pos } from './typescript-editor.mjs';

const plugin = `module.exports = () => {
  let text = 'usual';
  return {
    onConfigurationChanged(config) { text = config.text; },
    create({ languageService }) {
      const proxy = Object.fromEntries(Object.keys(languageService).map(key => [key, (...args) => languageService[key](...args)]));
      proxy.getQuickInfoAtPosition = (...args) => {
        const info = languageService.getQuickInfoAtPosition(...args);
        return info && { ...info, documentation: [{ kind: 'text', text: 'Birds are ' + text }] };
      };
      return proxy;
    },
  };
};`;

test('extensions add plugins to the built-in TypeScript, and configure them', async t => {
  const root = mkdtempSync(join(tmpdir(), 'plugins-'));
  t.after(() => rmSync(root, { recursive: true, force: true, maxRetries: 5 }));
  mkdirSync(join(root, 'node_modules/bird-plugin'), { recursive: true });
  writeFileSync(join(root, 'node_modules/bird-plugin/package.json'), JSON.stringify({ name: 'bird-plugin', version: '1.0.0', main: 'index.js' }));
  writeFileSync(join(root, 'node_modules/bird-plugin/index.js'), plugin);
  writeFileSync(join(root, 'package.json'), JSON.stringify({ publisher: 'gpui', name: 'birds', version: '1.0.0', main: './main.js',
    engines: { vscode: '^1.100.0' }, activationEvents: ['onCommand:birds.configure'],
    contributes: { commands: [{ command: 'birds.configure', title: 'Configure' }],
      typescriptServerPlugins: [{ name: 'bird-plugin', enableForWorkspaceTypeScriptVersions: true }] } }));
  writeFileSync(join(root, 'main.js'), `const { commands, extensions, window } = require('vscode');
exports.activate = context => context.subscriptions.push(commands.registerCommand('birds.configure', async () => {
  const typescript = await extensions.getExtension('vscode.typescript-language-features').activate();
  typescript.getAPI(0).configurePlugin('bird-plugin', { text: 'loud' });
  window.showInformationMessage('"configured"');
}));`);
  const { h, edit, ask } = await editor(t, undefined, undefined, root);
  edit('app.ts', 'const bird = 1;', pos(0, 7));
  assert.match((await ask('hover', pos(0, 7))).markdown, /Birds are usual/);
  h.command('birds.configure');
  assert.equal(await h.message(), 'configured');
  let shown = '';
  for (let i = 0; i < 20 && !shown.includes('loud'); i++) shown = (await ask('hover', pos(0, 7))).markdown;
  assert.match(shown, /Birds are loud/);
  await h.stop();
});
