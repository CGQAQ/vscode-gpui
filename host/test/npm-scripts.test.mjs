import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { delimiter, join } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

// Nothing here may reach a registry, so "npm" is a small program that writes
// down what it was asked. Scripts run with Node itself.
function fakeNpm(dir) {
  const bin = join(dir, 'bin'), log = join(dir, 'npm.log'), script = join(bin, 'npm.mjs');
  mkdirSync(bin);
  writeFileSync(script, `import { appendFileSync } from 'node:fs';
    appendFileSync(${JSON.stringify(log)}, process.argv.slice(2).join(' ') + '\\n');
    console.log(JSON.stringify({ description: 'Counts sheep.', 'dist-tags.latest': '3.2.1', homepage: 'https://example.com/sheep' }));`);
  writeFileSync(join(bin, 'npm.cmd'), `@"${process.execPath}" "${script}" %*\r\n`);
  writeFileSync(join(bin, 'npm'), `#!/bin/sh\nexec "${process.execPath}" "${script}" "$@"\n`);
  chmodSync(join(bin, 'npm'), 0o755);
  const key = Object.keys(process.env).find(name => name.toUpperCase() === 'PATH');
  return { env: { [key]: bin + delimiter + process.env[key] }, asked: () => existsSync(log) ? readFileSync(log, 'utf8') : '' };
}

const manifest = JSON.stringify({
  name: 'farm', scripts: { build: 'node work.mjs build', test: 'node work.mjs test' }, dependencies: { sheep: '^3.0.0' },
}, null, 2);

async function start(t, settings, bundled = 'npm') {
  const p = project(t), npm = fakeNpm(p.dir), file = join(p.root, 'package.json');
  mkdirSync(join(p.root, '.vscode'));
  mkdirSync(join(p.root, 'packages', 'barn'), { recursive: true });
  writeFileSync(file, manifest);
  writeFileSync(join(p.root, 'work.mjs'), 'console.log("did " + process.argv[2]);');
  writeFileSync(join(p.root, 'packages', 'barn', 'package.json'), '{ "scripts": { "clean": "node -v" } }');
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify({ 'npm.scriptRunner': 'node', 'npm.fetchOnlinePackageInfo': false, ...settings }));
  p.env = { ...npm.env, CODE_GPUI_BUILTIN_EXTENSIONS: bundled };
  const h = await launch(t, p);
  let version = 0, session = 0;
  return {
    h, p, npm, file, ...suggestions(h),
    edit(marked) {
      const at = marked.indexOf('|'), text = marked.replace('|', '');
      const before = text.slice(0, at).split('\n');
      const position = pos(before.length - 1, before.at(-1).length);
      const doc = { type: 'document', path: file, version: ++version, languageId: 'json', text, dirty: text !== manifest, active: true,
        anchor: position, activePosition: position };
      h.send(doc);
      return doc;
    },
    async hover(doc) {
      h.send({ type: 'language', feature: 'hover', path: doc.path, version: doc.version, position: doc.activePosition, session: ++session });
      return (await h.next('lookup')).markdown;
    },
    async tree(fits) {
      for (;;) {
        const { tree } = await h.next('tree');
        if (tree.id === 'npm' && fits(tree)) return tree;
      }
    },
    async finish() {
      const review = await h.next('taskConfirm');
      assert.equal(review.cwd, p.root);
      h.result(review, true);
      let output = '';
      for (;;) {
        const { event } = await h.next('task');
        if (event.op === 'output') output += event.text;
        if (event.op === 'ended') return output.trim();
      }
    },
  };
}
const at = (text, word) => text.replace(word, word.slice(0, 2) + '|' + word.slice(2));

test('the view of scripts opens them, runs them and says how to debug them', async t => {
  const { h, file, tree, finish } = await start(t);
  while (!(await h.next('menus')).palette?.['npm.focus']) { /* It looks for scripts first. */ }
  h.command('npm.focus');
  const shown = await tree(tree => tree.rows.length > 3);
  const labels = shown.rows.map(row => '  '.repeat(row.depth) + row.label);
  assert.deepEqual(labels.slice(0, 5).map(label => label.trimEnd().replaceAll('\\', '/')),
    ['package.json', '  build', '  test', 'packages/barn/package.json', '  clean']);
  const act = (label, command) => h.send({ type: 'treeAction', action: 'menu', id: 'npm', token: shown.token, command,
    handle: shown.rows.find(row => row.label === label).handle });
  const menu = shown.actions[shown.rows[1].menu];
  assert.deepEqual(menu.primary.map(entry => entry.id), ['npm.debugScript', 'npm.runScript']);

  h.send({ type: 'treeAction', action: 'open', id: 'npm', version: shown.version, handle: shown.rows[2].handle });
  const open = await h.next('open');
  assert.equal(open.path, file);
  h.send({ type: 'document', path: file, version: 1, languageId: 'json', text: manifest, active: true, dirty: false });
  h.result(open);
  act('build', 'npm.runScript');
  assert.match(await finish(), /did build/);

  assert.equal(shown.collapseAll, true);
  act('test', 'npm.debugScript');
  const ask = await h.next('pick');
  assert.match(ask.title, /Turn on the extension JavaScript Debugger/);
  h.result(ask, 0);
  const extension = await h.next('nativeCommand');
  assert.deepEqual([extension.id, extension.arg], ['workbench.extensions.action.showExtensionsWithIds', ['gpui.javascript-debug', 'ms-vscode.js-debug']]);
  h.result(extension);
  h.send({ type: 'treeAction', action: 'collapseAll', id: 'npm', version: shown.version });
  await tree(tree => tree.rows.length === 2);
  await h.stop();
});

test('scripts are tasks, and a hover over their names runs them', async t => {
  const { h, hover, edit, finish } = await start(t);
  const text = await hover(edit(at(manifest, 'build')));
  assert.match(text, /\[Run Script\]\(command:npm\.runScriptFromHover\?.*\[Debug Script\]\(command:npm\.debugScriptFromHover/s);
  const args = JSON.parse(decodeURIComponent(/runScriptFromHover\?([^ ]+)/.exec(text)[1]));
  h.send({ type: 'command', id: 'npm.runScriptFromHover', args: [args] });
  assert.match(await finish(), /did build/);
  h.send({ type: 'command', id: 'workbench.action.tasks.runTask', args: ['npm: test'] });
  assert.match(await finish(), /did test/);
  await h.stop();
});

test('packages are only looked up online when the setting allows it', async t => {
  for (const allowed of [false, true]) {
    const { h, npm, hover, edit, suggest } = await start(t, { 'npm.fetchOnlinePackageInfo': allowed });
    const text = await hover(edit(at(manifest, 'sheep')));
    if (allowed) assert.match(text, /Counts&nbsp;sheep\..*3\.2\.1/s);
    assert.equal(npm.asked().includes('view'), allowed);
    if (!allowed) {
      // Names come from a short list of the extension.
      await suggest(edit(manifest.replace('"sheep": "^3.0.0"', '"she|"')));
      const versions = await suggest(edit(manifest.replace('"^3.0.0"', '"|"')));
      assert.ok(!versions.some(item => item.label.includes('3.2.1')));
      assert.equal(npm.asked().includes('view'), false);
    }
    await h.stop();
  }
});

test('Gulp, Grunt and Jake offer their tasks when a setting turns them on', async t => {
  const p = project(t), bin = join(p.root, 'node_modules', '.bin');
  mkdirSync(bin, { recursive: true });
  // A folder can't turn them on by itself.
  mkdirSync(join(p.dir, 'state'));
  writeFileSync(join(p.dir, 'state', 'settings.json'),
    JSON.stringify({ 'gulp.autoDetect': 'on', 'grunt.autoDetect': 'on', 'jake.autoDetect': 'on' }));
  const answers = {
    gulp: 'clean\nbuild-gulp\n',
    grunt: 'Available tasks\n       build-grunt  Builds everything. *\n\nTasks run in the order specified.\n',
    jake: 'jake build-jake      # Builds everything.\n',
  };
  for (const [name, text] of Object.entries(answers)) {
    writeFileSync(join(p.root, { gulp: 'gulpfile.js', grunt: 'Gruntfile.js', jake: 'Jakefile' }[name]), '');
    const script = join(bin, name + '.mjs');
    writeFileSync(script, `process.stdout.write(${JSON.stringify(text)});`);
    writeFileSync(join(bin, name + '.cmd'), `@"${process.execPath}" "${script}" %*\r\n`);
    writeFileSync(join(bin, name), `#!/bin/sh\nexec "${process.execPath}" "${script}" "$@"\n`);
    chmodSync(join(bin, name), 0o755);
  }
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'gulp,grunt,jake' };
  const h = await launch(t, p);
  h.command('workbench.action.tasks.runTask');
  const kinds = (await h.take('Show All Tasks...')).items.map(item => item.label);
  for (const kind of ['gulp', 'grunt', 'jake']) assert.ok(kinds.includes(kind), kind + ' in ' + kinds);
  const labels = (await h.rows()).items.map(item => item.label);
  for (const label of ['gulp: build-gulp', 'grunt: build-grunt', 'jake: build-jake']) assert.ok(labels.includes(label), label + ' in ' + labels);
  await h.stop();
});
