import assert from 'node:assert/strict';
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><path d="M1 1h14v14z"/></svg>';

async function fixture(t, eager = false) {
  const p = project(t);
  const extension = (name, options) => {
    const root = join(p.dir, name);
    mkdirSync(root);
    writeFileSync(join(root, 'package.json'), JSON.stringify({
      name, publisher: 'Test', version: '1.0.0', engines: { vscode: '^1.100.0' }, ...options,
    }));
    return root;
  };
  const inactive = extension('inactive');
  const other = extension('other');
  p.env = { CODE_GPUI_DISABLED_EXTENSIONS: '["test.inactive"]' };
  const root = extension('icons', {
    main: './extension.cjs', activationEvents: [eager ? '*' : 'onWebviewPanel:test.panel'],
    contributes: {
      commands: [{ command: 'icons.set', title: 'Set icon' }],
      customEditors: [{ viewType: 'test.icons', displayName: 'Icons', selector: [{ filenamePattern: '*.js' }] }],
      icons: { 'panel-add': { description: 'Add', default: 'add' } },
    },
  });
  mkdirSync(join(root, 'media'));
  for (const name of ['light.svg', 'dark #1.svg']) writeFileSync(join(root, 'media', name), svg);
  writeFileSync(join(root, 'media', 'huge.svg'), ' '.repeat(65537));
  writeFileSync(join(other, 'other.svg'), svg);
  writeFileSync(join(p.root, 'workspace.svg'), svg);
  if (process.platform !== 'win32') symlinkSync(join(other, 'other.svg'), join(root, 'media', 'link.svg'));
  writeFileSync(join(root, 'extension.cjs'), `
    const { window, commands, ViewColumn, Uri, ThemeIcon } = require('vscode');
    exports.activate = context => {
      const asset = name => Uri.joinPath(context.extensionUri, 'media', name);
      const assign = panel => {
        panel.iconPath = asset('light.svg');
        panel.webview.html = '<p>Page</p>';
      };
      if (${eager}) assign(window.createWebviewPanel('test.panel', 'Startup', ViewColumn.One));
      let panel;
      context.subscriptions.push(
        window.registerWebviewPanelSerializer('test.panel', { deserializeWebviewPanel: assign }),
        window.registerCustomEditorProvider('test.icons', { resolveCustomTextEditor: (_, view) => assign(view) }),
        commands.registerCommand('icons.set', action => {
          if (action === 'open') {
            panel = window.createWebviewPanel('test.panel', 'Page', ViewColumn.One);
            panel.iconPath = new ThemeIcon('panel-add');
            panel.webview.html = '<p>Page</p>';
          } else if (action === 'pair') panel.iconPath = { light: asset('light.svg'), dark: asset('dark #1.svg') };
          else if (action === 'clear') panel.iconPath = undefined;
          else if (action === 'remote') panel.iconPath = Uri.parse('https://example.invalid/no.svg');
          else if (action === 'query') panel.iconPath = asset('light.svg').with({ query: 'v=1' });
          else if (action === 'unknown') panel.iconPath = new ThemeIcon('unknown-panel-glyph');
          else if (action === 'replace') {
            panel.iconPath = asset('light.svg');
            panel.iconPath = new ThemeIcon('add');
          } else if (action === 'dispose') {
            panel.iconPath = asset('light.svg');
            panel.dispose();
          } else if (typeof action === 'object') panel.iconPath = { light: asset('light.svg'), dark: Uri.file(action.path) };
          else panel.iconPath = asset(action);
        }),
      );
    };
  `);
  const h = await launch(t, p, inactive, other, root);
  const set = action => h.send({ type: 'command', id: 'icons.set', args: [action] });
  return { h, p, other, set };
}

const image = (id, dark = 'media/light.svg') => ({ type: 'panelIcon', id, root: 1, light: 'media/light.svg', dark });

test('startup panels publish local artwork after ready announces active roots', async t => {
  const { h } = await fixture(t, true);
  assert.ok(!h.pendingTypes().includes('panelIcon'));
  assert.deepEqual(h.ready.extensions.map(e => [e.id, e.root]), [['Test.other', 1], ['Test.icons', 2]]);
  const { id } = await h.next('panel');
  assert.deepEqual(await h.next('panelIcon'), image(id));
  await h.stop();
});

test('WebviewPanel.iconPath publishes after panel creation, changes independently and resets', async t => {
  const { h, set } = await fixture(t);
  set('open');
  const { id } = await h.next('panel');
  assert.ok(!h.pendingTypes().includes('panelIcon'));
  const first = await h.next('panelIcon');
  assert.equal(first.iconId, 'panel-add');
  assert.equal([...first.icon].length, 1);
  set('light.svg');
  assert.deepEqual(await h.next('panelIcon'), image(id));
  set('pair');
  assert.deepEqual(await h.next('panelIcon'), image(id, 'media/dark #1.svg'));
  set('replace');
  assert.deepEqual(await h.next('panelIcon'), { type: 'panelIcon', id, iconId: 'add', icon: first.icon });
  set('clear');
  assert.deepEqual(await h.next('panelIcon'), { type: 'panelIcon', id });
  set('dispose');
  assert.equal((await h.next('dispose')).id, id);
  set('open');
  const next = await h.next('panel');
  set('light.svg');
  assert.equal((await h.next('panelIcon')).id, next.id);
  assert.deepEqual(await h.next('panelIcon'), image(next.id));
  assert.ok(!h.pendingTypes().some(type => ['panel', 'reveal', 'panelIcon'].includes(type)));
  await h.stop();
});

test('panel icons reject remote, workspace, foreign extension, missing, oversized and invalid assets', async t => {
  const { h, p, other, set } = await fixture(t);
  set('open');
  const { id } = await h.next('panel');
  await h.next('panelIcon');
  const invalid = ['remote', 'query', 'unknown', 'missing.svg', 'huge.svg',
    { path: join(other, 'other.svg') }, { path: join(p.root, 'workspace.svg') }];
  if (process.platform !== 'win32') invalid.push('link.svg');
  for (const action of invalid) {
    set(action);
    assert.deepEqual(await h.next('panelIcon'), { type: 'panelIcon', id }, JSON.stringify(action));
  }
  await h.stop();
});

test('restored panels and custom editors use their own provider assets', async t => {
  const { h, p } = await fixture(t);
  h.send({ type: 'restoreWebviews', panels: [{
    id: 'previous', title: 'Page', viewType: 'test.panel', owner: 'test.icons', column: 0, active: true, state: 'null',
  }] });
  const restored = await h.next('panel');
  assert.equal(restored.restoredFrom, 'previous');
  assert.deepEqual(await h.next('panelIcon'), image(restored.id));
  h.send({ type: 'document', path: p.path, languageId: 'javascript', active: true, text: 'source', version: 1 });
  h.send({ type: 'openEditor', path: p.path, viewType: 'test.icons' });
  const custom = await h.next('panel');
  assert.equal(custom.custom.path, p.path);
  assert.equal(custom.serializer, undefined);
  assert.deepEqual(await h.next('panelIcon'), image(custom.id));
  await h.stop();
});
