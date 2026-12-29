import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const parts = {
  settings: [
    { key: 'editor.tabSize', help: 'How wide a tab is here.', default: 4, choices: [2, 4, 8], scope: 'language-overridable' },
    { key: 'files.autoSave', help: 'When files are saved.', default: 'off', choices: ['off', 'afterDelay'], scope: 'resource' },
    { key: 'workbench.colorTheme', help: 'The colors.', default: 'Night', choices: [], scope: 'window' },
    { key: 'gpui.own', help: 'Only this editor has it.', default: true, choices: [true, false], scope: 'application' },
  ],
  themes: ['Night', 'Day'],
  commands: { 'workbench.action.openSettings': 'Preferences: Open Settings' },
  keys: ['editorTextFocus', 'editorLangId'],
};

function extension(dir) {
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name: 'sample', publisher: 'gpui', version: '1.0.0', engines: { vscode: '^1.100.0' },
    contributes: {
      configuration: { title: 'Sample', properties: {
        'sample.mode': { type: 'string', enum: ['fast', 'slow'], default: 'fast', description: '%mode%' },
        'sample.path': { type: 'string', scope: 'machine', description: 'A path.' },
      } },
      commands: [{ command: 'sample.run', title: 'Run Sample' }],
      debuggers: [
        { type: 'sample', label: 'Sample Debugger', configurationAttributes: { launch: { required: ['program'], properties: { program: { type: 'string', description: 'What runs.' } } } },
          configurationSnippets: [{ label: 'Sample: Launch', body: { name: 'Launch', type: 'sample', request: 'launch' } }] },
        { type: '*', configurationAttributes: { launch: { properties: { everywhere: { type: 'boolean' } } } } },
      ],
      taskDefinitions: [{ type: 'sample', required: ['target'], properties: { target: { type: 'string', description: 'What is built.' } } }],
      problemMatchers: [{ name: 'sample', owner: 'sample', pattern: { regexp: '^(.*)$', message: 1 } }],
    },
  }));
  writeFileSync(join(dir, 'package.nls.json'), JSON.stringify({ mode: 'How it works.' }));
}

async function editor(t, contents) {
  const p = project(t), sample = join(p.dir, 'sample'), pack = join(p.dir, 'main.i18n.json');
  if (contents) writeFileSync(pack, JSON.stringify({ contents }));
  mkdirSync(sample);
  extension(sample);
  p.env = { CODE_GPUI_BUILTIN_JSON: '1', CODE_GPUI_BUILTIN_EXTENSIONS: 'configuration-editing',
    CODE_GPUI_LANGUAGE_FILE: contents && pack };
  const h = await launch(t, p, sample);
  let version = 0, session = 0, asked;
  // `|` is the cursor.
  function edit(path, marked) {
    const at = marked.indexOf('|'), text = marked.replace('|', '');
    const before = text.slice(0, Math.max(at, 0)).split('\n');
    const position = pos(before.length - 1, before.at(-1).length);
    const doc = { type: 'document', path, version: ++version, languageId: 'jsonc', text, dirty: true, active: true,
      anchor: position, activePosition: position };
    h.send(doc);
    return doc;
  }
  // The editor tells once what it has, and only for files that need it.
  async function answer({ path }) {
    if (asked || !/(settings|keybindings|launch|tasks)\.json$|\.code-workspace$/.test(path)) return;
    asked = await h.next('schemaParts');
    h.result(asked, parts);
  }
  const { suggest } = suggestions(h);
  return {
    p, h, edit, answer,
    async labels(doc) {
      const [items] = await Promise.all([suggest(doc), answer(doc)]);
      return items.map(item => item.label);
    },
    async hover(doc) {
      h.send({ type: 'language', feature: 'hover', path: doc.path, version: doc.version, position: doc.activePosition, session: ++session });
      const [reply] = await Promise.all([h.next('lookup'), answer(doc)]);
      return reply.markdown;
    },
    async problems(doc, expected) {
      await answer(doc);
      for (;;) {
        const items = (await h.next('diagnostics')).items.filter(item => item.path === doc.path);
        if (items.some(item => item.message.includes(expected))) return items;
      }
    },
  };
}

test('settings have their names, texts, values and problems', async t => {
  const { p, h, edit, labels, hover, problems } = await editor(t);
  const user = join(p.dir, 'state', 'settings.json'), folder = join(p.root, '.vscode', 'settings.json');
  for (const [path, name] of [[user, 'user'], [join(p.dir, 'state', 'profiles', 'a', 'settings.json'), 'profile']]) {
    const names = await labels(edit(path, '{\n  "|"\n}'));
    for (const key of ['editor.tabSize', 'files.autoSave', 'gpui.own', 'sample.mode', 'sample.path', '[rust]']) assert.ok(names.includes(key), `${name}: ${key}`);
    assert.ok(!names.includes('chat.agent.enabled'), 'Settings of other editors are left out.');
  }
  assert.deepEqual((await labels(edit(folder, '{\n  "gpui.|"\n}'))).filter(name => name === 'gpui.own'), []);
  assert.deepEqual(await labels(edit(user, '{\n  "files.autoSave": |\n}')), ['"afterDelay"', '"off"']);
  const openers = await labels(edit(user, '{\n  "workbench.externalUriOpeners": { "*.example.org": | }\n}'));
  assert.deepEqual(openers.filter(label => /^"/.test(label)).sort(), ['"default"', '"workbench.integratedBrowser"']);
  assert.ok((await labels(edit(user, '{\n  "[rust]": {\n    "|"\n  }\n}'))).includes('editor.tabSize'));
  assert.match(await hover(edit(user, '{\n  "editor.tab|Size": 2\n}')), /How wide a tab is here/);
  assert.match(await hover(edit(user, '{\n  "sample.mo|de": "slow"\n}')), /How it works/);
  assert.deepEqual(await labels(edit(user, '{\n  "workbench.colorTheme": |\n}')), ['"Day"', '"Night"']);
  const items = await problems(edit(user, '{\n  "workbench.colorTheme": "Other", "editor.tabSize": "wide"\n}'), 'Incorrect type');
  assert.equal(items.length, 1);
  await problems(edit(folder, '{\n  "sample.path": "C:/x"\n}'), 'only has an effect in your user settings');
  // The server of another computer has the settings for its programs.
  for (const start of ['/home/me/.vscode-server', '/c%3A/Users/me/.box-server']) {
    const there = `vscode-remote://test%2Bbox${start}/data/Machine/settings.json`;
    const names = await labels(edit(there, '{\n  "|"\n}'));
    for (const key of ['editor.tabSize', 'sample.mode', 'sample.path', '[rust]']) assert.ok(names.includes(key), `${start}: ${key}`);
    assert.ok(!names.includes('gpui.own'), start);
    await problems(edit(there, '{\n  "gpui.own": false\n}'), 'only has an effect in your user settings');
  }
  await h.stop();
});

test('a language pack translates the texts of the schemas', async t => {
  const { p, h, edit, labels, hover } = await editor(t, {
    'vs/workbench/contrib/files/browser/files.contribution': { 'files.autoSave.off': 'Jamais enregistré.' },
    'vs/workbench/contrib/tasks/common/jsonSchemaCommon': { 'JsonSchema.tasks': 'Les tâches.' },
  });
  const user = join(p.dir, 'state', 'settings.json');
  assert.match(await hover(edit(user, '{\n  "files.autoSave": "o|ff"\n}')), /Jamais enregistré/);
  assert.match(await hover(edit(user, '{\n  "files.autoSave": "after|Delay"\n}')), /automatically saved after/);
  // The names and values are the same in all languages.
  assert.deepEqual(await labels(edit(user, '{\n  "files.autoSave": |\n}')), ['"afterDelay"', '"off"']);
  assert.match(await hover(edit(join(p.root, '.vscode', 'tasks.json'), '{\n  "version": "2.0.0",\n  "ta|sks": []\n}')), /Les tâches/);
  await h.stop();
});

test('launch files know the debuggers of extensions, and tasks their kinds and matchers', async t => {
  const { p, h, edit, labels, problems } = await editor(t);
  const launchFile = join(p.root, '.vscode', 'launch.json'), tasks = join(p.root, '.vscode', 'tasks.json');
  const wrap = text => `{\n  "version": "0.2.0",\n  "configurations": [\n    ${text}\n  ]\n}`;
  assert.ok((await labels(edit(launchFile, wrap('|')))).includes('Sample: Launch'));
  const names = await labels(edit(launchFile, wrap('{ "type": "sample", "request": "launch", "|" }')));
  for (const name of ['program', 'everywhere', 'preLaunchTask', 'windows']) assert.ok(names.includes(name), name);
  await problems(edit(launchFile, wrap('{ "type": "sample", "request": "launch", "name": "Go" }')), 'program');
  const work = text => `{\n  "version": "2.0.0",\n  "tasks": [\n    ${text}\n  ]\n}`;
  assert.ok((await labels(edit(tasks, work('{ "type": "sample", "|" }')))).includes('target'));
  assert.ok((await labels(edit(tasks, work('{ "type": "shell", "problemMatcher": | }')))).includes('"$sample"'));
  await h.stop();
});

test('shortcuts name commands and conditions, and workspaces their parts', async t => {
  const { p, h, edit, labels, hover } = await editor(t);
  const keys = join(p.dir, 'state', 'keybindings.json');
  const names = await labels(edit(keys, '[\n  { "key": "f9", "command": | }\n]'));
  for (const name of ['"workbench.action.openSettings"', '"cursorMove"', '"sample.run"', '"editorScroll"']) assert.ok(names.includes(name), name);
  assert.ok((await labels(edit(keys, '[\n  { "key": "f9", "command": "cursorMove", "args": { "|" } }\n]'))).includes('to'));
  const conditions = edit(keys, '[\n  { "key": "f9", "command": "cursorMove", "when": "|" }\n]');
  const ask = labels(conditions);
  h.result(await h.next('schemaParts'), parts);
  const known = await ask;
  for (const name of ['editorTextFocus', 'resourceExtname', 'explorerViewletVisible']) assert.ok(known.includes(name), name);

  const workspace = join(p.root, 'all.code-workspace');
  const inside = await labels(edit(workspace, '{\n  "folders": [],\n  "|"\n}'));
  for (const name of ['settings', 'launch', 'tasks', 'extensions']) assert.ok(inside.includes(name), name + ' in ' + inside);
  assert.ok((await labels(edit(workspace, '{\n  "folders": [],\n  "settings": {\n    "|"\n  }\n}'))).includes('sample.mode'));
  assert.match(await hover(edit(workspace, '{\n  "fol|ders": []\n}')), /folders of the workspace/);
  await h.stop();
});

test('extension lists, variables, snippets and the symbols of launch files work as in VS Code', async t => {
  const { p, h, edit, labels } = await editor(t);
  const list = join(p.root, '.vscode', 'extensions.json');
  assert.ok((await labels(edit(list, '{\n  "|"\n}'))).includes('recommendations'));
  // The language services that the app has itself can't be installed.
  assert.deepEqual(await labels(edit(list, '{\n  "recommendations": [\n    "|"\n  ]\n}')), ['gpui.sample']);
  const tasks = join(p.root, '.vscode', 'tasks.json');
  assert.ok((await labels(edit(tasks, '{\n  "tasks": [{ "label": "a", "type": "shell", "command": "${|" }]\n}'))).some(name => name.includes('workspaceFolder')));
  for (const path of [join(p.dir, 'state', 'snippets', 'rust.json'), join(p.root, '.vscode', 'own.code-snippets')]) {
    assert.ok((await labels(edit(path, '{\n  "Print": {\n    "|"\n  }\n}'))).includes('prefix'), path);
  }
  const doc = edit(join(p.root, '.vscode', 'launch.json'), '{\n  "configurations": [\n    { "name": "First" },\n    { "name": "Second" }\n  ]\n}');
  h.send({ type: 'documentSymbols', session: 5, path: doc.path, version: doc.version });
  assert.ok((await h.next('documentSymbols')).items.some(item => item.name === 'First'));
  await h.stop();
});

test('a profile can be read from a gist without an account', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'configuration-editing' };
  // Stands in for GitHub.
  const content = JSON.stringify({ name: 'Shared', settings: JSON.stringify({ settings: '{"editor.tabSize":2}' }) });
  p.preload = 'data:text/javascript,' + encodeURIComponent(`globalThis.fetch = async url => {
    if (url !== 'https://api.github.com/gists/abc123') throw new Error('Unexpected request ' + url);
    return Response.json({ id: 'abc123', html_url: 'https://gist.github.com/abc123',
      files: { Shared: { filename: 'Shared', content: ${JSON.stringify(content)} } } });
  }`);
  const h = await launch(t, p);
  h.command('workbench.profiles.actions.importProfile');
  const places = await h.next('pick');
  const github = places.items.find(item => item.label === 'GitHub');
  h.result(places, github.handle);
  h.result(await h.next('pick'), 'abc123');
  const question = await h.next('modalMessage');
  h.result(question, question.buttons[0].handle);
  assert.ok((await h.next('pick')).items.some(item => item.label === 'editor.tabSize'));
  await h.stop();
});
