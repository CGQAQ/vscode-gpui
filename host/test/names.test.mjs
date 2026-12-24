// A screen reader only finds what has a name. This looks for buttons, links and
// rows in the sources that can be clicked and have none.
import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { join, sep } from 'node:path';
import test from 'node:test';

const NAMES = /^(named|ticked|link|tab|says|rows|role|aria_label)$/;
// The arrow of a row and a mark that belongs to it: the row says what they show.
const PARTS = ['chevron', 'problem-places', 'refactor-fold', 'artifact-twistie', 'repository-twistie', 'test-arrow', 'contents-fold'];
// A row that gets its name where its list is made, and free space of a bar.
const OTHERS = ['breakpoint-row', 'tab-space'];
// The editor for changes of several files. These still need names.
const LATER = ['many-pair', 'many-header'];

const blank = text => text.replace(/[^\n]/g, ' ');

/** The same text, with spaces in place of comments and strings. */
export function code(text) {
  const parts = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|\bb?r(#*)"[\s\S]*?"\1|"(?:\\[\s\S]|[^"\\])*"|'(?:\\[^']*|[^'\\])'/g;
  return text.replace(parts, part => (part[0] === '/' ? ' ' : '"') + blank(part.slice(1)));
}

function closing(text, at) {
  let depth = 0;
  for (; at < text.length; at++) {
    if ('([{'.includes(text[at])) depth++;
    else if (')]}'.includes(text[at]) && !--depth) return at;
  }
  return text.length;
}

/** The methods that are called one after the other from here on. */
export function chain(text, at) {
  const calls = [];
  const method = /\s*\??\s*\.\s*(\w+)\s*(?:::<[^(]*>)?\(/y;
  for (;;) {
    method.lastIndex = at;
    const found = method.exec(text);
    if (!found) return calls;
    at = closing(text, method.lastIndex - 1) + 1;
    calls.push(found[1]);
  }
}

export function nameless(text) {
  const plain = code(text);
  const found = [];
  for (const { index } of plain.matchAll(/\.id\(/g)) {
    const calls = chain(plain, index);
    if (!calls.includes('on_click') || calls.some(name => NAMES.test(name))) continue;
    const id = text.slice(index + 4, closing(plain, index + 3));
    const name = /"([^"]*)"/.exec(id)?.[1] ?? id;
    found.push({ line: text.slice(0, index).split('\n').length, name });
  }
  return found;
}

test('what can be clicked has a name for a screen reader', async () => {
  const root = join(import.meta.dirname, '../../src');
  const files = (await readdir(root, { recursive: true })).filter(file => file.endsWith('.rs') && !file.split(sep).includes('smoke'));
  const lost = [];
  let count = 0;
  for (const file of files) {
    const text = await readFile(join(root, file), 'utf8');
    count += text.split('.on_click(').length - 1;
    for (const { line, name } of nameless(text)) {
      if (![...PARTS, ...OTHERS, ...LATER].includes(name)) lost.push(`src/${file.replaceAll(sep, '/')}:${line} ${name}`);
    }
  }
  assert.ok(count > 300);
  assert.deepEqual(lost, [], 'Give these a role and a name, for example with .named(Role::Button, "Close") of view/roles.rs.');
});

test('only a chain of calls with a click and without a name counts', () => {
  const click = '.on_click(cx.listener(|_, _, _, _| {}))';
  const find = text => nameless(text).map(one => one.name);
  assert.deepEqual(find('div().id("a").child(")")' + click), ['a']);
  assert.deepEqual(find('div()\n    .id(("b", ix))\n    // .named(\n    .w(px(3.))\n    ' + click), ['b']);
  assert.deepEqual(find('div().id("c").named(Role::Button, "C")' + click), []);
  // The name of a child is not the name of the button around it.
  assert.deepEqual(find('div().id("d").child(div().id("e").named(Role::Button, "E"))' + click), ['d']);
  assert.deepEqual(find('div().id("f").child(div())'), []);
});
