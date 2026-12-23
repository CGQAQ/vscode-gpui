import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const expand = 'editor.emmet.action.expandAbbreviation';
const pos = character => ({ line: 0, character });
const stop = (index, start) => ({ index, start, end: start });
const tabBinding = menus => menus.bindings.find(b => b.id === expand && b.key === 'tab');

async function editor(t, settings = {}) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_EMMET: '1' };
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  const h = await launch(t, p);
  assert.deepEqual(h.ready.extensions, []);
  let version = 0;
  function open(languageId, text, caret = text.length, anchor = caret) {
    const doc = {
      type: 'document', path: join(p.root, 'page.' + languageId), version: ++version,
      languageId, explicitLanguage: true, text, active: true, dirty: true,
      anchor: pos(anchor), activePosition: pos(caret),
    };
    h.send(doc);
    return doc;
  }
  let items;
  async function complete(doc) {
    h.send({ type: 'complete', path: doc.path, version: doc.version, session: doc.version, position: doc.activePosition });
    return items = (await h.next('completions')).items;
  }
  async function accept(doc, index) {
    assert.ok(index >= 0, 'Expected an Emmet suggestion');
    h.send({ type: 'acceptCompletion', session: doc.version, id: items[index].id, version: doc.version, position: doc.activePosition });
    const edit = await h.next('completionEdit');
    h.result(edit);
    return edit;
  }
  return { h, open, complete, accept };
}

test('Emmet publishes its editor commands, filters Quick Open and leaves Tab alone by default', async t => {
  const { h, open } = await editor(t);
  const show = 'workbench.action.showEmmetCommands';
  const commands = new Map(h.ready.builtinCommands.map(({ id, title }) => [id, title]));
  assert.equal(commands.get(expand), 'Emmet: Expand Abbreviation');
  assert.equal(commands.get(show), 'Show Emmet Commands');
  assert.equal((await h.next('menus')).palette[expand], 0);
  open('html', 'div');
  const menus = await h.next('menus');
  assert.ok(menus.palette[expand]);
  assert.equal(tabBinding(menus).enabled, 0);
  h.command(show);
  assert.deepEqual(await h.next('quickOpen'), { type: 'quickOpen', query: '>Emmet: ' });
  await h.stop();
});

test('Emmet expands an HTML abbreviation through the editor command with editable snippet fields', async t => {
  const { h, open } = await editor(t);
  const doc = open('html', 'a.cta');
  h.command(expand);
  const edit = await h.next('edit');
  assert.equal(edit.path, doc.path);
  assert.equal(edit.version, doc.version);
  assert.equal(edit.text, '<a href="" class="cta"></a>');
  assert.deepEqual(edit.tabstops, [stop(1, 9), stop(0, edit.text.indexOf('</a>'))]);
  h.result(edit);
  await h.stop();
});

test('Emmet suggests nested markup while typing and expands CSS inside a rule', async t => {
  const { h, open, complete, accept } = await editor(t);
  const html = open('html', 'ul>li.item$*2');
  const items = await complete(html);
  const list = await accept(html, items.findIndex(item => item.label === html.text));
  assert.equal(list.text, '<ul>\n\t<li class="item1"></li>\n\t<li class="item2"></li>\n</ul>');
  assert.deepEqual(list.tabstops, [stop(1, list.text.indexOf('</li>')), stop(0, list.text.lastIndexOf('</li>'))]);
  const css = open('css', '.card { m10 }', 11);
  const properties = await complete(css);
  const margin = await accept(css, properties.findIndex(item => item.label === 'margin: 10px;'));
  assert.equal(margin.text, '.card { margin: 10px; }');
  await h.stop();
});

test('Emmet wraps just the selected text with the supplied abbreviation', async t => {
  const { h, open } = await editor(t);
  open('html', 'before selected after', 15, 7);
  h.send({ type: 'command', id: 'editor.emmet.action.wrapWithAbbreviation', args: [{ abbreviation: 'strong.tip' }] });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'before <strong class="tip">selected</strong> after');
  h.result(edit);
  await h.stop();
});

test('Emmet honors workspace language mappings and exclusions', async t => {
  const { h, open, complete } = await editor(t, {
    'emmet.includeLanguages': { plaintext: 'html' },
    'emmet.excludeLanguages': ['css'],
  });
  const mapped = await complete(open('plaintext', 'article.card'));
  assert.ok(mapped.some(item => item.label === 'article.card'));
  // Only the word of the file is left.
  assert.deepEqual((await complete(open('css', '.card { m10 }', 11))).map(item => [item.label, item.kind]), [['.card', 18]]);
  await h.stop();
});

test('Emmet delegates Tab to the native editor when expansion is enabled but there is no abbreviation', async t => {
  const { h, open } = await editor(t, { 'emmet.triggerExpansionOnTab': true });
  await h.next('menus');
  const doc = open('html', '  ');
  const menus = await h.next('menus');
  // Only text editor focus, with or without a selection, dirty buffer or secondary cursors.
  assert.equal(tabBinding(menus).enabled, 0x000f000f);
  h.command(expand);
  const tab = await h.next('editorCommand');
  assert.equal(tab.command, 'tab');
  assert.equal(tab.path, doc.path);
  assert.equal(tab.version, doc.version);
  h.result(tab);
  await h.stop();
});
