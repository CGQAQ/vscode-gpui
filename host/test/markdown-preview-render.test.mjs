import assert from 'node:assert/strict';
import test from 'node:test';
import { render } from '../builtin/markdown/preview.mjs';

const source = 'file:///project/guide.md';
const defaults = { nonce: 'bWQtcHJldmlldw==', cspSource: 'vscode-resource:', source, version: 9 };
const preview = (text, options) => render(text, { ...defaults, ...options });
const content = html => html.match(/<main id="preview">([\s\S]*?)<\/main>/)[1];

test('headings and fragment links use language-service slugs, including Unicode and duplicate headings', () => {
  const { html, targets } = preview([
    '[jump](#USE-%E4%B8%AD%E6%96%87) [next](#use-中文-1) [top](#) [bad](#%FF)',
    '# Use **中文**',
    '## Use `中文`',
    '## Use 中文-1',
    '[How](sample.md) to *start*',
    '===========================',
  ].join('\r\n'));
  const main = content(html);
  assert.match(main, /<h1 id="md-use-中文" data-line="1">Use <strong>中文<\/strong>/);
  assert.match(main, /href="#md-use-中文">jump/);
  assert.match(main, /href="#md-use-中文-1">next/);
  assert.match(main, /href="#preview">top/);
  assert.match(main, /aria-disabled="true">bad/);
  assert.equal([...main.matchAll(/ id="md-use-中文-1"/g)].length, 1);
  assert.match(main, /id="md-how-to-start" data-line="4"/);
  assert.deepEqual(targets, ['sample.md']);
});

test('block source lines, fenced examples, nested lists, quotes and table alignment survive CSP', () => {
  const { html } = preview([
    '> Notes', '', '- [x] **done**', '- [ ] next', '  - nested', '',
    '| Left | Right |', '| :--- | ---: |', '| x | y |', '',
    '~~~js', '<img src=x>', 'alert("!")', '~~~', '', '    hello <world>', '',
  ].join('\n'));
  const main = content(html);
  assert.match(main, /<blockquote>\s*<p data-line="0">Notes/);
  assert.match(main, /<li class="task checked" data-line="2"><strong>done<\/strong>/);
  assert.match(main, /<li class="task" data-line="3">next\s*<ul>/);
  assert.match(main, /<tr data-line="8">/);
  assert.match(main, /<td data-align="right">y<\/td>/);
  assert.doesNotMatch(main, / style=/);
  assert.match(main, /<code data-line="10" data-code="11" data-end="13" class="language-js">&lt;img src=x&gt;\nalert\(&quot;!&quot;\)/);
  assert.match(main, /<pre data-line="15".*?><code>hello &lt;world&gt;/);
  assert.match(html, /var\(--vscode-editor-background/);
  assert.match(html, /var\(--vscode-editor-font-family/);
});

test('link targets stay out of navigation attributes and rendering options apply independently', () => {
  const markdown = '"Smart"\nhttps://example.org\n\n[read][r]\n\n[r]: <docs/part 2.md#intro> "Open & go"';
  const { html, targets } = preview(markdown, { linkify: true, breaks: true, typographer: true });
  assert.deepEqual(targets, ['https://example.org', 'docs/part%202.md#intro']);
  assert.match(content(html), /“Smart”<br>\s*<a href="#" data-index="0">/);
  assert.match(content(html), /<a href="#" data-index="1" title="Open &amp; go">read/);
  assert.doesNotMatch(content(html), /<a [^>]*(?:https:|docs\/)/);
  const plain = preview(markdown);
  assert.deepEqual(plain.targets, ['docs/part%202.md#intro']);
  assert.match(content(plain.html), /&quot;Smart&quot;\nhttps:\/\/example\.org/);
});

test('HTML, attribute and source text cannot escape the nonce-only page', () => {
  const attack = '</script><script>alert(1)</script><iframe src="https://example.org"></iframe>';
  const { html } = preview(attack + '\n\n[click](javascript:alert(1))\n\n[other](other.md "x&quot; onclick=&quot;bad")',
    { source: 'file:///a?"' + attack, cspSource: 'https:; script-src *' });
  assert.equal(html.match(/<script\b/g).length, 1);
  assert.equal(html.match(/<\/script>/g).length, 1);
  assert.match(html, /default-src 'none'; img-src 'none'; style-src 'nonce-bWQtcHJldmlldw=='; script-src 'nonce-bWQtcHJldmlldw=='/);
  assert.match(html, /<style nonce="bWQtcHJldmlldw==">/);
  assert.match(html, /<script nonce="bWQtcHJldmlldw==" data-preview="/);
  assert.doesNotMatch(html, /<iframe|unsafe-inline|unsafe-eval|href="javascript:|<a [^>]*" onclick=/i);
  assert.match(content(html), /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
  assert.throws(() => preview('hello', { nonce: 'bad" nonce' }), /Invalid preview nonce/);
});

test('images use only resolved local webview resources and preserve safe alt text', () => {
  const requested = [];
  const { html } = preview([
    '![safe **icon**](asset%20one.png "icon") ![again](asset%20one.png)',
    '![remote](https://example.org/a) ![relative](//example.org/a)',
    '![inline](data:image/png;base64,abc) ![encoded](%2F%2Fexample.org/x)',
    '![bad](broken.png) ![escaped](fake.png) ![outside](../escape.png)',
  ].join('\n'), { resolveImage(src) {
    requested.push(src);
    if (src === 'broken.png') throw new Error('Missing asset');
    if (src === 'fake.png') return 'vscode-resource://local.evil/a.png';
    if (src.startsWith('../')) return;
    return 'vscode-resource://local/project/' + src;
  } });
  const main = content(html);
  assert.deepEqual(requested, ['asset%20one.png', 'broken.png', 'fake.png', '../escape.png']);
  assert.equal(main.match(/<img /g).length, 2);
  assert.match(main, /<img src="vscode-resource:\/\/local\/project\/asset%20one.png" alt="safe icon" title="icon">/);
  assert.match(main, /Image unavailable">remote<\/span>/);
  assert.doesNotMatch(main, /example\.org|local\.evil|data:image/);
  const win = preview('![ok](small.jpg)', {
    cspSource: 'https://vscode-resource.local', resolveImage: () => 'https://vscode-resource.local/c%3A/small.jpg',
  });
  assert.match(win.html, /img-src https:\/\/vscode-resource\.local;/);
  assert.match(content(win.html), /src="https:\/\/vscode-resource\.local\/c%3A\/small\.jpg"/);
  assert.doesNotMatch(content(preview('![bad](a)', { resolveImage: () => 'https://example.org/img.png' }).html), /<img/);
});

// Run the page script itself against the host's message contract. Each
// source line has a deterministic height, including the lines inside a fence.
function page(options = {}, previous) {
  const { html } = preview('# One\n\n[visit](docs.md)\n\n~~~js\nx\ny\n~~~\n\n## Two\n\n[back](#one)', options);
  const [, encoded, script] = html.match(/<script nonce="[^"]+" data-preview="([^"]*)">([\s\S]*?)<\/script>/);
  const previewData = encoded.replaceAll('&quot;', '"').replaceAll('&amp;', '&');
  const messages = [], states = [], frames = [];
  const listeners = {};
  const addEventListener = (type, fn) => { listeners[type] = fn; };
  const window = { addEventListener, scrollY: 0, scrollTo(_, y) { this.scrollY = y; } };
  const nodes = Array.from(content(html).matchAll(/<[^>]*data-line="(\d+)"[^>]*>/g), ([tag, line]) => {
    const dataset = Object.fromEntries(Array.from(tag.matchAll(/data-(\w+)="(\d+)"/g), m => [m[1], m[2]]));
    const start = +(dataset.code ?? line);
    return {
      dataset,
      closest(selector) { return selector === '[data-line]' ? this : null; },
      getBoundingClientRect() {
        return { top: 18 + 20 * start - window.scrollY, height: 20 * ((+dataset.end || start + 1) - start) };
      },
    };
  });
  const document = {
    addEventListener, currentScript: { dataset: { preview: previewData } },
    querySelectorAll: () => nodes,
    getElementById: id => id === 'md-one' ? nodes[0] : undefined,
  };
  const api = { getState: () => previous, setState: state => states.push(state), postMessage: data => messages.push(data) };
  new Function('acquireVsCodeApi', 'document', 'window', 'requestAnimationFrame', script)(
    () => api, document, window, callback => frames.push(callback));
  function click(index, detail = 1) {
    let prevented = false;
    const target = {
      dataset: { index }, getAttribute: () => '#md-one', closest() { return this; },
    };
    listeners.click({ target, detail, preventDefault() { prevented = true; } });
    assert.ok(prevented);
    listeners.dblclick({ target });
  }
  return { messages, states, frames, nodes, window, listeners, click };
}

test('the page restores matching state, follows only versioned scroll requests and preserves newer manual scrolling', () => {
  const p = page({ locked: true }, { source, line: 6, locked: false });
  assert.deepEqual(p.messages, [{ type: 'ready', version: 9 }]);
  assert.deepEqual(p.states, [{ source, line: 6, locked: true }]);
  assert.equal(p.window.scrollY, 120);
  p.listeners.message({ data: { type: 'scroll', version: 8, line: 0 } });
  p.listeners.message({ data: { type: 'scroll', version: 9, line: -2 } });
  p.listeners.message({ data: { type: 'scroll', version: 9, line: 2 }, source: {} });
  assert.equal(p.window.scrollY, 120);
  p.listeners.message({ data: { type: 'scroll', version: 9, line: 9 } });
  assert.equal(p.window.scrollY, 180);
  p.window.scrollY = 100;
  p.listeners.scroll();
  p.listeners.scroll();
  assert.equal(p.frames.length, 1);
  p.frames.shift()();
  p.listeners.load();
  assert.equal(p.states.at(-1).line, 5);
  assert.equal(p.window.scrollY, 100);
  assert.equal(page({}, { source: 'file:///other.md', line: 6 }).states[0].line, 0);
  assert.equal(page({ line: 0 }, { source, line: 6 }).states[0].line, 0);
});

test('the page routes clicks by index, navigates anchors locally and reveals exact code lines on double-click', () => {
  const p = page({ line: 2 });
  p.click('0');
  p.click('0', 2);
  p.click(undefined);
  assert.equal(p.window.scrollY, 0);
  assert.equal(p.states.at(-1).line, 0);
  p.listeners.dblclick({ target: p.nodes.find(node => node.dataset.code), clientY: 143 });
  assert.deepEqual(p.messages, [
    { type: 'ready', version: 9 },
    { type: 'open', index: 0, version: 9 },
    { type: 'reveal', line: 6, version: 9 },
  ]);
});
