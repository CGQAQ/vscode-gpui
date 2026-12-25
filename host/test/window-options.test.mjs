import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import { launch, project } from './helpers.mjs';

test('extensions read how a window starts and looks', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'options', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const settings = v.workspace.getConfiguration('workbench');
    const names = ['panel.opensMaximized', 'panel.showLabels', 'secondarySideBar.showLabels',
      'notifications.position', 'notifications.showInTitleBar', 'startupEditor', 'tips.enabled', 'reduceMotion',
      'welcomePage.walkthroughs.openOnInstall',
      'namedLayouts.enabled', 'sash.autoHideGrippers', 'sash.autoHideGrippersDelay', 'fontAliasing'];
    await v.window.showInformationMessage(JSON.stringify(names.map(name => settings.inspect(name).defaultValue)));
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(),
    ['preserve', true, true, 'bottom-right', true, 'welcomePage', true, 'auto', true, false, true, 2000, 'default']);
  await h.stop();
});

test('extensions read which cards a window has, and know the commands for their density', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'cards', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const settings = v.workspace.getConfiguration();
    const names = ['workbench.experimental.modernUI', 'workbench.experimental.modernUIUppercaseViewHeaders',
      'workbench.experimental.modernUIEditorTabStyle', 'window.density.layout', 'workbench.sizeCustomizations'];
    await v.window.showInformationMessage(JSON.stringify(names.map(name => settings.inspect(name).defaultValue)));
    const known = await v.commands.getCommands();
    const ids = ['default', 'compact'].map(name => 'workbench.action.setLayoutDensity.' + name);
    await v.window.showInformationMessage(JSON.stringify(ids.map(id => known.includes(id))));
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [false, false, 'connected', 'default', {}]);
  assert.deepEqual(await h.message(), [true, true]);
  await h.stop();
});

test('extensions read what a click does in lists', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'clicks', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const settings = v.workspace.getConfiguration('workbench');
    const names = ['list.horizontalScrolling', 'tree.enableStickyScroll', 'tree.stickyScrollMaxItemCount',
      'list.openMode', 'list.multiSelectModifier', 'tree.expandMode', 'tree.indent', 'tree.renderIndentGuides',
      'list.scrollByPage'];
    await v.window.showInformationMessage(JSON.stringify(names.map(name => settings.inspect(name).defaultValue)));
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [false, true, 7, 'singleClick', 'ctrlCmd', 'singleClick', 8, 'onHover', false]);
  await h.stop();
});

test('extensions read what breadcrumbs show', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'crumbs', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + (async () => {
    const all = v.workspace.getConfiguration('breadcrumbs');
    const names = ['enabled', 'filePath', 'symbolPath', 'symbolSortOrder', 'icons', 'symbolPathSeparator', 'showInUntitledFiles'];
    const values = names.map(name => all.inspect(name).defaultValue);
    const kinds = Object.entries(all).filter(([name, value]) => name.startsWith('show') && value === true);
    await v.window.showInformationMessage(JSON.stringify([...values, kinds.length]));
  }).toString());
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [true, 'on', 'on', 'position', true, '.', false, 27]);
  await h.stop();
});

test('pages of extensions hear about reduced motion', () => {
  const classes = new Set();
  const style = { setProperty() {}, removeProperty() {} };
  const listeners = [];
  const media = { matches: false, addEventListener: (_, listener) => listeners.push(listener) };
  const window = { matchMedia: () => media };
  window.top = window;
  const document = {
    readyState: 'complete', documentElement: { style }, addEventListener() {},
    body: { dataset: {}, classList: {
      add: name => classes.add(name),
      remove: (...names) => names.forEach(name => classes.delete(name)),
      toggle: (name, on) => on ? classes.add(name) : classes.delete(name),
    } },
  };
  const script = readFileSync(new URL('../../src/webview/theme.js', import.meta.url), 'utf8');
  runInNewContext(script, { window, document });
  const reduced = motion => {
    window.__gpuiColorTheme({ kind: 'dark', id: 'x', label: 'X', colors: {}, motion });
    return classes.has('vscode-reduce-motion');
  };
  assert.deepEqual(['on', 'off', 'auto', null].map(reduced), [true, false, false, false]);
  media.matches = true;
  listeners.forEach(listener => listener());
  assert.ok(classes.has('vscode-reduce-motion'));
  assert.deepEqual(['on', 'off', 'auto', null].map(reduced), [true, false, true, true]);
});
