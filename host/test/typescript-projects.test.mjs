import assert from 'node:assert/strict';
import { chmodSync, existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri } from './helpers.mjs';
import { editor, pos } from './typescript-editor.mjs';

const server = resolve('node_modules/typescript/lib/tsserver.js');
const compiler = resolve('node_modules/typescript/lib/tsc.js');

// A TypeScript of the workspace that notes how it was started. With `idle`
// nothing else happens, so that no option can reach the network.
function local(write, { version = '5.8.2', idle = false } = {}) {
  write('node_modules/typescript/package.json', JSON.stringify({ name: 'typescript', version }));
  write('node_modules/typescript/lib/tsserver.js', `
    const { appendFileSync } = require('node:fs');
    appendFileSync(require('node:path').join(__dirname, '../../../started'),
      JSON.stringify({ args: process.argv.slice(2), node: process.execArgv }) + '\\n');
    ${idle ? 'process.stdin.resume(); process.on("disconnect", () => process.exit());' : `require(${JSON.stringify(server)});`}
  `);
}
const started = root => existsSync(join(root, 'started'))
  ? readFileSync(join(root, 'started'), 'utf8').trim().split('\n').map(line => JSON.parse(line)) : [];
async function until(read) {
  for (let i = 0; i < 100; i++) {
    const value = read();
    if (value) return value;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  assert.fail('Nothing happened: ' + read);
}

// Waits until an entry of the status of the language has this text.
function statuses(h) {
  let items = [];
  return async (id, text) => {
    for (;;) {
      const item = items.find(item => item.id.endsWith(id));
      if (item && (text === undefined || item.parts[0]?.text === text)) return item;
      ({ items } = await h.next('languageStatus'));
    }
  };
}

test('commands restart the server, open the project and say what the file belongs to', async t => {
  const { h, root, edit, ask, problems } = await editor(t, write => {
    write('tsconfig.json', '{ "compilerOptions": { "strict": true } }');
  });
  const doc = edit('app.ts', 'export const count: number = "";');
  await problems(items => items.length === 1);
  const status = statuses(h);
  const project = await status('projectStatus', 'tsconfig.json');
  assert.equal(project.source, 'JavaScript and TypeScript Language Features');
  await status('version', '5.9.3');

  h.command('typescript.restartTsServer');
  await problems(items => !items.length);
  await problems(items => items.length === 1 && items[0].path === doc.path);
  assert.match((await ask('hover', pos(0, 14))).markdown, /count: number/);

  h.command('typescript.goToProjectConfig');
  const open = await h.next('open');
  assert.equal(open.path, join(root, 'tsconfig.json'));
  h.result(open, undefined, false);
  h.command('typescript.reloadProjects');
  assert.match((await ask('hover', pos(0, 14))).markdown, /count: number/);
  await h.stop(/Error: Cannot open .*tsconfig\.json/);
});

test('a file without a project offers a configuration', async t => {
  const { h, edit, ask } = await editor(t);
  edit('app.js', 'export const count = 1;');
  await ask('hover', pos(0, 14));
  h.command('javascript.goToProjectConfig');
  const question = await h.next('pick');
  assert.match(question.title, /not part of a JavaScript project/);
  assert.deepEqual(question.items.map(item => item.label), ['Configure jsconfig.json']);
  h.result(question, undefined, false);
  await h.stop();
});

test('the log opens after someone turned it on', async t => {
  const { h, edit, ask } = await editor(t);
  edit('app.ts', 'export const count = 1;');
  await ask('hover', pos(0, 14));
  h.command('typescript.openTsServerLog');
  const question = await h.next('pick');
  assert.match(question.title, /logging is off/);
  assert.deepEqual(question.items.map(item => item.label), ['Enable logging and restart TS server']);
  h.result(question, question.items[0].handle);
  assert.match((await ask('hover', pos(0, 14))).markdown, /count/);
  h.command('typescript.openTsServerLog');
  const open = await h.next('open');
  assert.match(open.path, /tsserver\.log$/);
  assert.match(readFileSync(open.path, 'utf8'), /Starting TS Server/);
  h.result(open, undefined, false);
  await h.stop(/Error: Cannot open .*tsserver\.log/);
});

test('a TypeScript of the workspace only runs after someone chose it', async t => {
  const { h, root, edit, ask } = await editor(t, write => local(write), { 'typescript.tsdk': 'node_modules/typescript/lib' });
  edit('app.ts', 'export const count = 1;');
  await ask('hover', pos(0, 14));
  assert.deepEqual(started(root), []);
  h.command('typescript.selectTypeScriptVersion');
  const pick = await h.next('pick');
  assert.match(pick.placeholder ?? pick.title, /Select the TypeScript version/);
  const [bundled, own] = pick.items;
  assert.deepEqual([bundled.label, bundled.description], ["• Use Code GPUI's Version", '5.9.3']);
  assert.deepEqual([own.label, own.description], ['Use Workspace Version', '5.8.2']);
  h.result(pick, own.handle);
  await statuses(h)('version', '5.8.2');
  assert.match((await ask('hover', pos(0, 14))).markdown, /count/);
  assert.equal(started(root).length, 1);
  await h.stop();
});

test('a setting asks once whether to use the TypeScript of the workspace', async t => {
  for (const answer of ['Dismiss', 'Allow']) {
    const settings = { 'js/ts.tsdk.path': 'node_modules/typescript/lib', 'js/ts.tsdk.promptToUseWorkspaceVersion': true };
    const shared = answer === 'Dismiss';
    const { h, root, edit, ask } = await editor(t, write => {
      local(write);
      if (shared) write('.vscode/settings.json', JSON.stringify(settings));
    }, shared ? {} : settings);
    edit('app.ts', 'export const count = 1;');
    const question = await h.next('pick');
    assert.match(question.title, /This workspace contains a TypeScript version/);
    assert.deepEqual(question.items.map(item => item.label), ['Allow', 'Dismiss', 'Never in this Workspace']);
    assert.deepEqual(started(root), []);
    h.result(question, question.items.find(item => item.label === answer).handle);
    if (answer === 'Allow') await until(() => started(root).length);
    assert.match((await ask('hover', pos(0, 14))).markdown, /count/);
    assert.equal(started(root).length, answer === 'Allow' ? 1 : 0);
    await h.stop();
  }
});

test('settings of the server reach its process, and nothing is downloaded by default', async t => {
  const arg = ({ args }, name) => args[args.indexOf(name) + 1];
  const start = async settings => {
    const { h, root, edit } = await editor(t, write => local(write, { idle: true }), {
      'js/ts.tsdk.path': 'node_modules/typescript/lib', 'js/ts.tsdk.promptToUseWorkspaceVersion': true, ...settings,
    });
    edit('app.ts', 'export const count = 1;');
    let question = await h.next('pick');
    // A log makes the server slow, which it says at first.
    if (settings['js/ts.tsserver.log']) {
      assert.match(question.title, /logging is currently enabled/);
      h.result(question, undefined, false);
      question = await h.next('pick');
    }
    assert.equal(question.items[0].label, 'Allow');
    h.result(question, question.items[0].handle);
    await until(() => started(root).length >= (settings['js/ts.tsserver.useSyntaxServer'] ? 2 : 1));
    const list = started(root);
    await h.stop();
    return list;
  };
  const [plain] = await start({});
  assert.ok(plain.args.includes('--disableAutomaticTypingAcquisition'));
  assert.ok(plain.node.includes('--max-old-space-size=3072'));
  assert.ok(plain.args.includes('--canUseWatchEvents'));
  assert.ok(!plain.args.includes('--logFile'));

  const list = await start({
    'js/ts.tsserver.useSyntaxServer': 'auto', 'js/ts.tsserver.maxMemory': 1024, 'js/ts.tsserver.log': 'terse',
    'js/ts.tsserver.automaticTypeAcquisition.enabled': true, 'js/ts.tsserver.watchOptions': { watchFile: 'useFsEvents' },
    'js/ts.locale': 'de', 'js/ts.tsserver.npm.path': 'none', 'js/ts.tsserver.pluginPaths': ['plugins'],
  });
  assert.equal(list.length, 2);
  const syntax = list.find(({ args }) => args.includes('--serverMode'));
  const full = list.find(item => item !== syntax);
  assert.ok(!full.args.includes('--disableAutomaticTypingAcquisition'));
  assert.ok(!full.args.includes('--canUseWatchEvents'));
  assert.ok(full.node.includes('--max-old-space-size=1024'));
  assert.equal(arg(full, '--logVerbosity'), 'terse');
  assert.equal(arg(full, '--locale'), 'de');
  assert.equal(arg(full, '--npmLocation'), '"none"');
  assert.match(arg(full, '--pluginProbeLocations'), /project[\\/]plugins/);
});

test('files that use a file, the source of a definition and sorted imports have commands', async t => {
  const { h, root, edit, ask } = await editor(t, write => {
    write('tsconfig.json', '{ "compilerOptions": { "module": "nodenext" } }');
    write('one.ts', "import { size } from 'box';\nexport const one = size;\n");
    write('two.ts', "import { one } from './one';\nconsole.log(one);\n");
    write('three.ts', "import './one';\n");
    box(write);
  }, {}, resolve('test/references-setting-fixture'));
  const doc = edit('one.ts', readFileSync(join(root, 'one.ts'), 'utf8'), pos(0, 10));
  await ask('hover', pos(0, 10));
  h.send({ type: 'explorerMenu', id: 1, path: doc.path, folder: false, root: false, languageId: 'typescript' });
  const menu = await h.next('explorerMenu');
  assert.deepEqual(menu.items.map(item => item.id), ['typescript.findAllFileReferences']);
  h.send({ type: 'command', id: menu.items[0].id, resource: doc.path });
  const found = await h.next('showLocations');
  assert.deepEqual(found.links.map(link => link.targetUri).sort(), ['three.ts', 'two.ts'].map(name => fileUri(join(root, name))));
  h.result(found, null);
  h.command('typescript.goToSourceDefinition');
  const open = await h.next('open');
  assert.equal(open.path, join(root, 'node_modules/box/index.js'));
  h.result(open, undefined, false);
  const text = "import { b } from './b';\nimport { a } from './a';\nexport { a, b };\n";
  edit('one.ts', text);
  h.command('typescript.sortImports');
  const command = await h.next('nativeCommand');
  assert.deepEqual([command.id, command.arg], ['editor.action.sourceAction', { kind: 'source.sortImports', apply: 'first' }]);
  h.result(command);
  h.send({ type: 'language', feature: 'codeAction', command: command.id, args: command.arg, path: doc.path,
    position: pos(0, 0), version: doc.version + 1 });
  const change = await h.next('edit');
  assert.equal(change.path, doc.path);
  assert.equal(change.text, "import { a } from './a';\nimport { b } from './b';\nexport { a, b };\n");
  h.result(change);
  await h.stop(/Error: Cannot open .*index\.js/g);
});

const box = write => {
  write('node_modules/box/package.json', '{ "name": "box", "version": "1.0.0", "main": "index.js", "types": "index.d.ts" }');
  write('node_modules/box/index.d.ts', 'export declare const size: number;\n');
  write('node_modules/box/index.js', 'exports.size = 3;\n');
};

test('settings check whole projects, shorten hovers and prefer the source of a definition', async t => {
  const { h, root, edit, ask, problems } = await editor(t, write => {
    box(write);
    write('part/tsconfig.json', '{ "compilerOptions": { "module": "nodenext", "types": [] } }');
    write('part/closed.ts', 'export const count: number = "";\n');
  }, {
    'js/ts.preferGoToSourceDefinition': true, 'js/ts.tsserver.experimental.enableProjectDiagnostics': true,
    'js/ts.hover.maximumLength': 20,
  });
  const sides = Array.from({ length: 12 }, (_, i) => `side${i}: size`);
  edit('part/app.ts', `import { size } from 'box';\nexport const shape = { ${sides.join(', ')} };\n`);
  // The whole project is checked.
  await problems(items => items.length === 1 && items[0].path === join(root, 'part/closed.ts'));
  assert.match((await ask('hover', pos(1, 15))).markdown, /\.\.\. \d+ more \.\.\./);
  const { links } = await ask('definition', pos(0, 10));
  assert.deepEqual(links.map(link => link.targetUri), [fileUri(join(root, 'node_modules/box/index.js'))]);
  await h.stop();
});

test('files without a project follow the settings', async t => {
  const { h, edit, problems } = await editor(t, () => {}, {
    'js/ts.implicitProjectConfig.strict': false, 'js/ts.implicitProjectConfig.strictNullChecks': false,
    'js/ts.implicitProjectConfig.checkJs': true,
  });
  edit('loose.js', 'const text = null;\nconst count = Number.parseInt(text, "ten");\nfunction one(value) { return value + count; }\n');
  const errors = items => items.filter(item => item.severity === 'error');
  assert.deepEqual(errors(await problems(items => errors(items).length)).map(item => item.message),
    ["Argument of type 'string' is not assignable to parameter of type 'number'."]);
  await h.stop();
});

test('typing > closes a tag and names of tags change together', async t => {
  for (const closes of [true, false]) {
    const { h, edit, ask } = await editor(t, write => write('tsconfig.json', '{ "compilerOptions": { "jsx": "preserve" } }'),
      { 'typescript.autoClosingTags': closes });
    edit('view.tsx', 'const view = <main', pos(0, 18));
    await ask('hover', pos(0, 7));
    edit('view.tsx', 'const view = <main>', pos(0, 19));
    if (closes) {
      const change = await h.next('edit');
      assert.equal(change.text, 'const view = <main></main>');
      h.result(change);
    } else {
      await new Promise(resolve => setTimeout(resolve, 600));
      assert.ok(!h.pendingTypes().includes('edit'));
    }
    await h.stop();
  }
});

test('each project has tasks to build it and to watch it, which list problems of closed files', async t => {
  const code = 'export const count: number = "";\n';
  const { h, root, edit, write, problems } = await editor(t, (write, root) => {
    write('tsconfig.json', '{ "compilerOptions": { "noEmit": true, "strict": true, "types": [] }, "files": ["app.ts", "open.ts"] }');
    write('app.ts', code);
    write('open.ts', code);
    const command = `"${process.execPath}" "${compiler}"`;
    write('node_modules/.bin/tsc.cmd', `@${command} %*\r\n`);
    write('node_modules/.bin/tsc', `#!/bin/sh\nexec ${command} "$@"\n`);
    chmodSync(join(root, 'node_modules/.bin/tsc'), 0o755);
    write('.vscode/tasks.json', JSON.stringify({ tasks: [
      { label: 'Compile', type: 'typescript', tsconfig: 'tsconfig.json', problemMatcher: ['$tsc'] },
    ] }));
  });
  edit('open.ts', code);
  await problems(items => items.length === 1);
  const run = async name => {
    h.send({ type: 'task', op: 'pick' });
    await h.take('typescript');
    const pick = await h.take(name);
    assert.deepEqual(pick.items.map(item => item.label), ['Compile', 'tsc: watch - tsconfig.json', 'Go back ↩']);
    h.result(await h.next('saveRequest'));
    h.result(await h.next('taskConfirm'), true);
  };
  const ended = async () => {
    for (;;) if ((await h.next('task')).event.op === 'ended') return;
  };
  // The server already tells about the open file.
  await run('Compile');
  const items = await problems(items => items.length === 2);
  assert.deepEqual(items.map(({ path, line, severity, source }) => [path, line, severity, source]).sort(),
    ['app.ts', 'open.ts'].map(name => [join(root, name), 0, 'error', 'ts']));
  await ended();

  await run('tsc: watch - tsconfig.json');
  while (!/ready. Watching for changes/.test((await h.next('task')).event.text));
  write('app.ts', 'export const name: string = 1;\n');
  await problems(items => items.some(item => /'number' is not assignable to type 'string'/.test(item.message)));
  h.send({ type: 'task', op: 'stop' });
  await ended();
  await h.stop();
});

test('a setting lists only the tasks that build or that watch', async t => {
  for (const found of ['build', 'watch']) {
    const { h, edit, ask } = await editor(t, write => write('tsconfig.json', '{}'), { 'js/ts.tsc.autoDetect': found });
    edit('app.ts', 'export const count = 1;');
    await ask('hover', pos(0, 14));
    h.send({ type: 'task', op: 'pick' });
    await h.take('typescript');
    const pick = await h.rows();
    assert.deepEqual(pick.items.map(item => item.label), ['tsc: ' + found + ' - tsconfig.json', 'Go back ↩']);
    h.result(pick, undefined, false);
    await h.stop();
  }
});
