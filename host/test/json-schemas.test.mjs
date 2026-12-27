import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileUri, launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const text = value => typeof value === 'string' ? value : JSON.stringify(value);
const flag = description => ({ type: 'object', properties: { enabled: { type: 'boolean', description } } });

/** A server on this computer in place of the web. */
async function web(t) {
  const files = new Map(), asked = [];
  const server = createServer((request, response) => {
    const { url, headers } = request;
    asked.push([url, headers['if-none-match'] ?? null]);
    const file = files.get(url);
    if (!file) return response.writeHead(404).end();
    if (file.location) return response.writeHead(302, { location: file.location }).end();
    if (file.etag && headers['if-none-match'] === file.etag) return response.writeHead(304).end();
    response.writeHead(200, file.etag ? { etag: file.etag } : {}).end(text(file.body));
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  t.after(() => new Promise(done => {
    server.closeAllConnections();
    server.close(done);
  }));
  return { files, asked, url: path => `http://127.0.0.1:${server.address().port}${path}` };
}

async function editor(t, { settings = {}, user, setup = () => {}, p = project(t) } = {}, ...extensions) {
  const own = join(p.dir, 'user.json');
  p.env = { CODE_GPUI_BUILTIN_JSON: '1', CODE_GPUI_USER_SETTINGS: own, ...p.env };
  const write = (path, value) => writeFileSync(join(p.root, path), text(value));
  if (user || !existsSync(own)) writeFileSync(own, text(user ?? {}));
  mkdirSync(join(p.root, '.vscode'), { recursive: true });
  write('.vscode/settings.json', settings);
  setup(write, p);
  const h = await launch(t, p, ...extensions);
  let version = 0, session = 0, entries = [];
  function edit(name, value, position = pos(0, 0), extra = {}) {
    const doc = {
      type: 'document', path: join(p.root, name), version: ++version, languageId: 'plaintext',
      text: text(value), dirty: true, active: true, anchor: position, activePosition: position, ...extra,
    };
    h.send(doc);
    return doc;
  }
  async function ask(type, doc, extra = {}) {
    h.send({ type, path: doc.path, version: doc.version, position: doc.activePosition, session: ++session, ...extra });
    if (type === 'language') return (await h.next('lookup')).markdown;
    return (await h.next(type)).items;
  }
  async function problems(doc, wanted) {
    for (;;) {
      const { items } = await h.next('diagnostics');
      const own = items.filter(item => item.path === doc.path);
      if (wanted ? own.some(item => wanted.test(item.message)) : !own.length) return own;
    }
  }
  // Until an entry in the status bar has this text and these details.
  async function status(shown, detail) {
    for (;;) {
      const item = entries.items?.find(({ parts }) => parts.map(part => part.text).join('') === shown);
      if (item && (detail === undefined || item.detail === detail)) return { ...item, revision: entries.revision };
      entries = await h.next('languageStatus');
    }
  }
  // A click on an entry of an earlier state does nothing.
  async function click(doc, shown, detail) {
    await status(shown, detail);
    await sleep(300);
    // The answer comes after all that the entries said until now.
    await ask('language', doc, { feature: 'hover' });
    while (h.pendingTypes().includes('languageStatus')) entries = await h.next('languageStatus');
    const item = await status(shown, detail);
    h.send({ type: 'languageStatusAction', revision: item.revision, id: item.id });
  }
  async function choose(doc, shown, detail) {
    for (;;) {
      await click(doc, shown, detail);
      const event = await h.next('pick', 'languageStatus');
      if (event.type === 'pick') return event;
      entries = event;
    }
  }
  const schemas = doc => choose(doc, 'Schema validated', 'JSON schema configured');
  return { h, p, own, write, edit, ask, problems, status, click, choose, schemas, ...suggestions(h) };
}

const about = (url, value = 42) => `{"$schema":${JSON.stringify(url)}, "enabled":${value}}`;
const inside = source => pos(0, source.indexOf('enabled') + 2);

test('a schema from a server helps with its parts, is asked again with its mark, and can be forgotten', async t => {
  const { files, asked, url } = await web(t);
  files.set('/main.json', { etag: '"one"', body: { type: 'object', properties: { enabled: { $ref: '/parts/flag.json' } } } });
  files.set('/parts/flag.json', { location: '/moved.json' });
  files.set('/moved.json', { body: { type: 'boolean', description: 'From the server.' } });
  const p = project(t);
  const source = about(url('/main.json'));
  const first = await editor(t, { p });
  let doc = first.edit('test.json', source, inside(source));
  assert.match(await first.ask('language', doc, { feature: 'hover' }), /From the server/);
  const [issue] = await first.problems(doc, /boolean/);
  assert.equal(issue.character, source.lastIndexOf('42'));
  // A second file needs the same ones, and nobody asks for them twice.
  const other = first.edit('other.json', source, inside(source));
  assert.match(await first.ask('language', other, { feature: 'hover' }), /From the server/);
  assert.deepEqual(asked, [['/main.json', null], ['/parts/flag.json', null], ['/moved.json', null]]);
  await first.status('Schema validated', 'JSON schema configured');
  await first.h.stop();

  // The server knows this version. Then it has another one.
  asked.length = 0;
  const second = await editor(t, { p });
  doc = second.edit('test.json', source, inside(source));
  await second.problems(doc, /boolean/);
  assert.deepEqual(asked[0], ['/main.json', '"one"']);
  files.set('/main.json', { etag: '"two"', body: flag('Another version.') });
  second.h.command('json.clearCache');
  assert.equal((await second.h.next('message')).text, 'JSON schema cache cleared.');
  for (;;) {
    const found = await second.ask('language', doc, { feature: 'hover' });
    if (/Another version/.test(found)) break;
    assert.match(found, /From the server|^$/);
  }
  assert.deepEqual(asked.at(-1), ['/main.json', null]);
  await second.h.stop();
});

test('a missing schema names the reason, and Retry asks again', async t => {
  const { files, url } = await web(t);
  const { h, edit, problems, status, click } = await editor(t);
  const doc = edit('test.json', about(url('/late.json')));
  const [issue] = await problems(doc, /Unable to load schema/);
  assert.equal(issue.message, `Unable to load schema from '${url('/late.json')}': Not Found. The requested location could not be found.`);
  assert.equal(issue.severity, 'warn');
  assert.equal(issue.character, '{"$schema":'.length);
  const item = await status('Schema download issue', 'Unable to resolve schema');
  assert.equal(item.command, 'Retry');
  files.set('/late.json', { body: flag('Now it is here.') });
  await click(doc, 'Schema download issue', 'Unable to resolve schema');
  await problems(doc, /boolean/);
  await h.stop();
});

test('places on the web need trust, which a fix gives them', async t => {
  const address = 'https://schemas.example.test/a/b.json';
  const { h, own, edit, problems, status, choose } = await editor(t, { user: { 'json.schemaDownload.trustedDomains': { 'https://other.test': true } } });
  const doc = edit('test.json', about(address), pos(0, 13));
  const [issue] = await problems(doc, /untrusted/);
  assert.equal(issue.message, `Unable to load schema from '${address}': Location ${address} is untrusted.`);
  const item = await status('Schema download issue', 'Location untrusted');
  assert.equal(item.command, 'Configure Trusted Domains');
  h.send({ type: 'language', path: doc.path, version: doc.version, position: doc.activePosition, session: 900, feature: 'codeAction' });
  const fixes = await h.next('codeActionList');
  assert.deepEqual(fixes.items.map(fix => fix.label), ['Configure Trusted Domains...']);
  h.result(fixes, undefined, false);
  const pick = await choose(doc, 'Schema download issue', 'Location untrusted');
  assert.deepEqual(pick.items.map(row => row.label),
    ['Trust Domain: https://schemas.example.test', 'Trust URI: ' + address, 'Configure Setting']);
  h.result(pick, pick.items[0].handle ?? 0);
  // The tests can't reach the internet, so the next problem is another one.
  await problems(doc, /This test has no connection/);
  // The places that VS Code trusts by itself come along.
  const sites = JSON.parse(readFileSync(own, 'utf8'))['json.schemaDownload.trustedDomains'];
  for (const site of ['https://other.test', 'https://schemas.example.test', 'https://json-schema.org/']) assert.equal(sites[site], true, site);
  await status('Schema download issue', 'Unable to resolve schema');
  await h.stop();
});

test('patterns for trusted places follow VS Code, and settings that name a schema trust it', async t => {
  const domains = { 'https://a.test/x': true, 'https://*.b.test/': true, 'https://c.test/no/': false, 'https://c.test': true };
  const { h, edit, problems } = await editor(t, { user: { 'json.schemaDownload.trustedDomains': domains },
    settings: { 'json.schemas': [{ url: 'https://named.test/one.json' }] } });
  for (const [address, trusted] of [
    ['https://a.test/x/y.json', true], ['https://a.test/xy.json', false], ['http://a.test/x', false],
    ['https://b.test/1', true], ['https://deep.in.b.test/1', true], ['https://notb.test/1', false],
    ['https://c.test/no/1', false], ['https://c.test/yes', true],
    ['https://named.test/one.json', true], ['https://named.test/two.json', false],
  ]) {
    const doc = edit('test.json', about(address));
    await problems(doc, new RegExp(`${address.replaceAll('.', '\\.')}': ` + (trusted ? 'This test has no connection' : 'Location ')));
  }
  await h.stop();
});

test('without downloads there is no problem in the file, only an entry in the status bar', async t => {
  const { asked, url } = await web(t);
  const { h, own, edit, problems, status } = await editor(t, { user: { 'json.schemaDownload.enable': false } });
  const doc = edit('test.json', about(url('/a.json')));
  const item = await status('Schema download issue', 'Download disabled');
  assert.equal(item.command, 'Configure');
  assert.equal(item.severity, 3);
  assert.deepEqual(await problems(doc), []);
  assert.deepEqual(asked, []);
  writeFileSync(own, '{}');
  await problems(doc, /Not Found/);
  await h.stop();
});

test('extensions name schemas with an address, in a file of their own and in a list', async t => {
  const { files, url } = await web(t);
  files.set('/recipe.json', { body: flag('A recipe.') });
  files.set('/listed.json', { body: flag('From a list.') });
  const p = project(t), extension = join(p.dir, 'extension');
  mkdirSync(extension);
  const put = (name, value) => writeFileSync(join(extension, name), text(value));
  put('package.json', { name: 'recipes', publisher: 'test', version: '1.0.0', engines: { vscode: '*' }, contributes: {
    jsonValidation: [
      { fileMatch: ['*.recipe.json', '!old.recipe.json'], url: url('/recipe.json') },
      { fileMatch: 'inside.json', url: './inside.json' },
    ],
    jsonValidationRegistry: [{ url: './list.json' }],
  } });
  put('inside.json', flag('In the extension.'));
  put('list.json', { schemas: [{ url: url('/listed.json'), fileMatch: ['listed.json'] }, { url: 1 }] });
  const { h, edit, ask, schemas } = await editor(t, { p }, extension);
  const source = '{"enabled":1}';
  for (const [name, wanted] of [['a.recipe.json', /A recipe/], ['old.recipe.json', /^$/], ['inside.json', /In the extension/], ['listed.json', /From a list/]]) {
    const doc = edit(name, source, inside(source));
    assert.match(await ask('language', doc, { feature: 'hover' }), wanted);
  }
  const pick = await schemas(edit('a.recipe.json', source));
  assert.deepEqual([pick.items[0].label, pick.items[0].detail], [url('/recipe.json'), 'Configured by extension: test.recipes']);
  assert.equal(pick.items.at(-1).label, 'Learn more about JSON schema configuration...');
  h.result(pick, undefined, false);
  await h.stop();
});

test('schemas can be anywhere on this computer, and patterns can start at the folder', async t => {
  const p = project(t);
  const { h, edit, ask, status, problems } = await editor(t, { p,
    user: { 'json.schemas': [{ url: fileUri(join(p.dir, 'user-schema.json')), fileMatch: ['mine.json'] }] },
    settings: { 'json.schemas': [
      { url: '../outside.json', fileMatch: ['${workspaceFolder}/top.json'] },
      { url: './nested/schema.json', fileMatch: ['nested/*.json'] },
    ] },
    setup(write) {
      mkdirSync(join(p.root, 'nested'));
      writeFileSync(join(p.dir, 'user-schema.json'), text(flag('For all folders.')));
      write('../outside.json', flag('Beside the folder.'));
      write('nested/schema.json', flag('In the folder.'));
    } });
  const source = '{"enabled":1}';
  for (const [name, wanted] of [['mine.json', /For all folders/], ['top.json', /Beside the folder/], ['nested/top.json', /In the folder/], ['other.json', /^$/]]) {
    const doc = edit(name, source, inside(source));
    assert.match(await ask('language', doc, { feature: 'hover' }), wanted);
  }
  await status('No schema validation', 'no JSON schema configured');
  // Another computer isn't asked for a file.
  await problems(edit('test.json', about('file://share.test/schema.json')), /Schemas on other computers are not loaded/);
  await problems(edit('test.json', about('untitled:one')), /Unable to load untitled:one/);
  await h.stop();
});

test('the schemas of the editor itself can be used and read', async t => {
  const { h, edit, ask, schemas } = await editor(t);
  const source = '{"$schema":"vscode://schemas/tasks","tasks":[]}';
  const doc = edit('test.json', source, pos(0, source.lastIndexOf('tasks') + 2));
  assert.match(await ask('language', doc, { feature: 'hover' }), /task/i);
  const pick = await schemas(doc);
  assert.equal(pick.items[0].label, 'vscode://schemas/tasks');
  const act = (action, more) => h.send({ type: 'quickInput', ...pick.options.live, action, ...more });
  act('selection', { value: [pick.items[0].handle] });
  act('accept');
  h.result(await h.next('schemaParts'), { settings: [], themes: [], commands: {}, keys: [] });
  const shown = await h.next('virtualDocument');
  assert.equal(shown.uri, 'vscode://schemas/tasks');
  assert.ok(JSON.parse(shown.text).definitions);
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'schema', kind: 'virtual', uri: shown.uri, title: shown.title }] });
  h.result(shown);
  await h.stop();
});

test('a long outline has a limit and an entry that says so, and Sort Document sorts keys', async t => {
  const { h, edit, ask, status } = await editor(t, { settings: { 'json.maxItemsComputed': 3 } });
  const long = edit('long.json', '{"d":4,"a":1,"c":3,"b":2,"e":5}');
  assert.equal((await ask('documentSymbols', long)).length, 4);
  const item = await status('Outline', 'only 3 document symbols shown for performance reasons');
  assert.equal(item.command, 'Configure');
  const doc = edit('short.json', '{"b":1,"a":{"d":1,"c":2}}');
  h.command('json.sort');
  const change = await h.next('edit');
  assert.deepEqual(Object.keys(JSON.parse(change.text)), ['a', 'b']);
  assert.match(change.text, /"c": 2,\s+"d": 1/);
  h.result(change);
  assert.equal(change.path, doc.path);
  await h.stop();
});

test('references inside a schema are links', async t => {
  const { h, edit, ask } = await editor(t);
  const source = '{"$ref":"#/definitions/a","definitions":{"a":{}}}';
  const doc = edit('test.json', source);
  await h.next('refreshDocumentLinks');
  const [link] = await ask('documentLinks', doc);
  assert.ok([source.indexOf('#'), source.indexOf('#') - 1].includes(link.start.character));
  await h.stop();
});
