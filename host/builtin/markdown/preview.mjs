import MarkdownIt from 'markdown-it';
import { githubSlugifier } from 'vscode-markdown-languageservice';

// Read the same heading content as the Markdown language service. Emphasis,
// links, inline code and image captions all contribute their visible text.
function plain(token) {
  if (token.children) return token.children.map(plain).join('');
  return ['text', 'code_inline', 'emoji'].includes(token.type) ? token.content : '';
}

const imageOrigins = new Map([
  ['vscode-resource:', 'vscode-resource://local'],
  ['https://vscode-resource.local', 'https://vscode-resource.local'],
]);

function localImage(src, origin, resolveImage) {
  if (!origin || !src || !resolveImage) return;
  try {
    const decoded = decodeURIComponent(src).trim();
    if (!decoded || /^(?:[a-z][a-z0-9+.-]*:|[\\/]{2}|#)|[\0\r\n\t]/i.test(decoded)) return;
    const resolved = resolveImage(src);
    if (!resolved) return;
    const uri = new URL(String(resolved));
    if (!uri.username && !uri.password && uri.protocol + '//' + uri.host === origin) return uri.href;
  } catch {
    // An invalid escape, missing file or rejected resource leaves readable alt text.
  }
}

const blockTypes = new Set(['heading_open', 'paragraph_open', 'tr_open', 'list_item_open', 'hr', 'code_block', 'fence']);

function annotate(tokens) {
  const slugs = githubSlugifier.createBuilder();
  const headings = new Map();
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    if (t.type === 'heading_open') {
      const title = plain(tokens[i + 1]);
      let slug = slugs.add(title).value;
      // An explicit "Title-1" can collide with the second "Title".
      while (headings.has(slug)) slug = slugs.add(title).value;
      // Prefix IDs to keep user headings out of the webview's global namespace.
      const id = 'md-' + slug;
      t.attrSet('id', id);
      headings.set(slug, id);
    }
    if (t.type === 'list_item_open' && tokens[i + 1]?.type === 'paragraph_open') {
      const first = tokens[i + 2]?.children?.[0];
      const mark = first?.type === 'text' && /^\[([ xX])\]\s+/.exec(first.content);
      if (mark) {
        t.attrSet('class', mark[1] === ' ' ? 'task' : 'task checked');
        first.content = first.content.slice(mark[0].length);
      }
    }
    // markdown-it represents table alignment with inline styles. Keep the
    // preview's nonce-only stylesheet policy by using fixed selectors instead.
    if (t.type === 'td_open' || t.type === 'th_open') {
      const align = t.attrGet('style')?.split(':')[1];
      if (align) t.attrs = [['data-align', align]];
    }
    if (!t.hidden && t.map && blockTypes.has(t.type)) {
      const [line, end] = t.map;
      t.attrSet('data-line', String(line));
      // Map fenced code to its content lines, excluding both delimiters.
      if (t.type === 'fence' || t.type === 'code_block') {
        const start = t.type === 'fence' ? line + 1 : line;
        t.attrSet('data-code', String(start));
        t.attrSet('data-end', String(start + Math.max(1, t.content.split('\n').length - 1)));
      } else if (end > line + 1 && t.type === 'paragraph_open') {
        t.attrSet('data-end', String(end));
      }
    }
  }
  return headings;
}

function fragment(href, headings) {
  if (href === '#') return 'preview';
  try {
    const key = decodeURIComponent(href.slice(1));
    return headings.get(githubSlugifier.fromFragment(key).value) ?? headings.get(githubSlugifier.fromHeading(key).value);
  } catch {
    return undefined;
  }
}

export function render(text, options) {
  const { nonce, cspSource, source, version, line, locked, resolveImage, breaks, linkify, typographer } = options;
  if (typeof nonce !== 'string' || !/^[A-Za-z0-9+/_-]+={0,2}$/.test(nonce)) throw new Error('Invalid preview nonce');
  const origin = imageOrigins.get(cspSource);
  const md = new MarkdownIt({ html: false, breaks: !!breaks, linkify: !!linkify, typographer: !!typographer });
  const escape = md.utils.escapeHtml;
  const env = {};
  const tokens = md.parse(text, env);
  const headings = annotate(tokens);
  const targets = [];
  const images = new Map();
  md.renderer.rules.link_open = (items, i) => {
    const token = items[i];
    const href = token.attrGet('href') ?? '';
    const title = token.attrGet('title');
    const tip = title ? ` title="${escape(title)}"` : '';
    if (href.startsWith('#')) {
      const id = fragment(href, headings);
      return id ? `<a href="#${escape(id)}"${tip}>` : `<a aria-disabled="true"${tip}>`;
    }
    // Never place a document URL in the DOM. The extension owns the target
    // list and applies its own policy after an explicit click.
    const index = targets.push(href) - 1;
    return `<a href="#" data-index="${index}"${tip}>`;
  };
  md.renderer.rules.image = (items, i) => {
    const token = items[i];
    const src = token.attrGet('src');
    const alt = escape(plain(token));
    if (!images.has(src)) images.set(src, localImage(src, origin, resolveImage));
    const uri = images.get(src);
    if (!uri) return `<span class="image-alt" title="Image unavailable">${alt || 'Image unavailable'}</span>`;
    const title = token.attrGet('title');
    return `<img src="${escape(uri)}" alt="${alt}"${title ? ` title="${escape(title)}"` : ''}>`;
  };
  const content = md.renderer.render(tokens, md.options, env);
  const config = escape(JSON.stringify({ source, line, locked: !!locked, version }));
  const policy = `default-src 'none'; img-src ${origin ? cspSource : "'none'"}; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'; base-uri 'none'; form-action 'none'`;
  const html = `<!doctype html>
<html><head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${policy}">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Markdown Preview</title>
<style nonce="${nonce}">${style}</style>
</head><body>
<main id="preview">${content}</main>
<script nonce="${nonce}" data-preview="${config}">${script}</script>
</body></html>`;
  return { html, targets };
}

const style = `
* { box-sizing: border-box }
body {
  margin: 0;
  padding: 0;
  color: var(--vscode-editor-foreground, #ccc);
  background: var(--vscode-editor-background, #1f1f1f);
  font: 14px/1.65 var(--vscode-font-family, system-ui, sans-serif);
  --rule: var(--vscode-contrastBorder, color-mix(in srgb, currentColor 19%, transparent));
  --muted: var(--vscode-descriptionForeground, currentColor);
  --accent: var(--vscode-textLink-foreground, #4daafc);
}
main { max-width: 62rem; margin: auto; padding: 1.25rem clamp(1.25rem, 5vw, 3.5rem) 4rem; overflow-wrap: anywhere }
main > :first-child { margin-top: 0 }
main > :last-child { margin-bottom: 0 }
p, blockquote, ul, ol, pre, table { margin: 0 0 1.1em }
h1, h2, h3, h4, h5, h6 { margin: 1.55em 0 .6em; font-weight: 600; line-height: 1.3; text-wrap: pretty }
h1, h2 { border-bottom: 1px solid var(--rule); padding-bottom: .3em; letter-spacing: -.02em }
h1 { font-size: 2em }
h2 { font-size: 1.55em }
h3 { font-size: 1.27em }
h4 { font-size: 1.08em }
h5, h6 { font-size: 1em }
h6, .image-alt { color: var(--muted) }
hr { margin: 1.7em 0; border: 0; border-top: 2px solid var(--rule) }
strong { font-weight: 600 }
a[href] { color: var(--accent); text-underline-offset: .17em; text-decoration: none }
a[href]:hover { color: var(--vscode-textLink-activeForeground, var(--accent)); text-decoration: underline }
a:focus-visible { outline: 1px solid var(--vscode-focusBorder, currentColor); outline-offset: 2px }
a[aria-disabled] { color: var(--muted); text-decoration: underline dotted }
img { max-width: 100%; height: auto; vertical-align: middle }
.image-alt { font-style: italic }
blockquote { border-inline-start: 4px solid var(--vscode-textBlockQuote-border, var(--accent));
  background: var(--vscode-textBlockQuote-background, color-mix(in srgb, currentColor 5%, transparent));
  padding: .7em 1em }
blockquote > :last-child, li > :last-child { margin-bottom: 0 }
ol, ul { padding-inline-start: 1.8em }
li + li { margin-top: .22em }
li > :is(ol, ul) { margin-top: .22em }
li.task { list-style-type: none }
li.task::before { content: "☐"; float: left; margin-inline-start: -1.4em; color: var(--muted) }
li.task.checked::before { content: "☑"; color: var(--accent) }
code, pre { font: var(--vscode-editor-font-size, 13px)/1.55 var(--vscode-editor-font-family, monospace) }
:not(pre) > code { padding: .13em .32em; border-radius: 4px;
  color: var(--vscode-textPreformat-foreground, inherit);
  background: var(--vscode-textPreformat-background, color-mix(in srgb, currentColor 10%, transparent)) }
pre { padding: .9rem 1rem; border-radius: 5px; overflow: auto; tab-size: 4; white-space: pre;
  background: var(--vscode-textCodeBlock-background, color-mix(in srgb, currentColor 6%, transparent)) }
pre code { display: block; width: max-content; min-width: 100% }
table { border-spacing: 0; border-collapse: collapse; width: max-content; max-width: 100%; overflow: auto; display: block }
td, th { padding: .45em .85em; text-align: left; border: 1px solid var(--rule) }
th { font-weight: 600; background: color-mix(in srgb, currentColor 8%, transparent) }
tbody tr:nth-child(even) { background: color-mix(in srgb, currentColor 3%, transparent) }
[data-align="right"] { text-align: right }
[data-align="center"] { text-align: center }
::selection { background: var(--vscode-editor-selectionBackground) }
@media (forced-colors: active) { a[href] { text-decoration: underline } }
`;

// The webview bridge is bound to an exact page URL. Handle fragments without
// changing location.hash, which would stop later messages reaching the host.
const script = `
(() => {
  const api = acquireVsCodeApi();
  const { source, line, locked, version } = JSON.parse(document.currentScript.dataset.preview);
  const valid = n => Number.isSafeInteger(n) && n >= 0;
  const blocks = Array.from(document.querySelectorAll('[data-line]'));
  const previous = api.getState();
  let saved;
  function remember(at) {
    if (saved === at) return;
    saved = at;
    api.setState({ source, line: at, locked });
  }
  // Find the last block starting at or before a source line or screen Y.
  // Both orders follow document order, so scrolling only needs log(n) reads.
  function find(before) {
    let lo = 0, hi = blocks.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (before(blocks[mid])) lo = mid + 1;
      else hi = mid;
    }
    return blocks[Math.max(0, lo - 1)];
  }
  function bounds(node) {
    const start = Number(node.dataset.code ?? node.dataset.line);
    const end = Number(node.dataset.end ?? start + 1);
    const rect = node.getBoundingClientRect();
    return { start, end, top: rect.top, step: rect.height / Math.max(1, end - start) };
  }
  function lineAt(node, y) {
    if (!node) return 0;
    const { start, end, top, step } = bounds(node);
    const row = step > 0 && Number.isFinite(y) ? Math.floor((y - top) / step) : 0;
    return Math.min(end - 1, start + Math.max(0, row));
  }
  const margin = 18;
  let lastTop;
  function show(at) {
    if (!valid(at)) return;
    const block = find(node => Number(node.dataset.line) <= at);
    let y = 0;
    if (block && at > 0) {
      const { start, end, top, step } = bounds(block);
      y = window.scrollY + top + step * Math.max(0, Math.min(at, end - 1) - start) - margin;
    }
    window.scrollTo(0, Math.max(0, y));
    lastTop = window.scrollY;
    remember(at);
  }
  let queued = false;
  window.addEventListener('scroll', () => {
    if (queued || lastTop === window.scrollY) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      if (lastTop === window.scrollY) return;
      lastTop = window.scrollY;
      const node = find(el => el.getBoundingClientRect().top <= margin + 1);
      remember(lastTop > 0 ? lineAt(node, margin + 1) : 0);
    });
  }, { passive: true });
  window.addEventListener('message', ({ data, source: sender }) => {
    if (sender && sender !== window) return;
    if (data?.type === 'scroll' && data.version === version) show(data.line);
  });
  document.addEventListener('click', event => {
    const link = event.target.closest('a[href]');
    if (!link) return;
    event.preventDefault();
    if (link.dataset.index !== undefined) {
      if (!(event.detail > 1)) api.postMessage({ type: 'open', index: Number(link.dataset.index), version });
    } else {
      const target = document.getElementById(link.getAttribute('href').slice(1));
      if (target) show(Number(target.dataset.line ?? 0));
    }
  });
  document.addEventListener('dblclick', event => {
    if (event.target.closest('a')) return;
    const node = event.target.closest('[data-line]');
    if (node) api.postMessage({ type: 'reveal', line: lineAt(node, event.clientY), version });
  });
  const initial = valid(line) ? line : previous?.source === source && valid(previous.line) ? previous.line : 0;
  show(initial);
  // Restoring after images settle keeps the same source block in view. Keep
  // any newer cursor or manual scroll position that arrived during loading.
  window.addEventListener('load', () => show(saved), { once: true });
  api.postMessage({ type: 'ready', version });
})();
`;
