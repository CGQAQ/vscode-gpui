// Colors for the code blocks of a preview. The names of classes are those of
// highlight.js, which VS Code's style sheet and the styles of users know. The
// app's own grammars find them, in a worker: a page that has new blocks is
// rendered once without colors, and again when they are there.
import { commands } from 'vscode';

const limit = 4 * 1024 * 1024;
const cache = new Map();
let size = 0, wanted = new Map(), work = Promise.resolve();

const classes = [
  [/^comment\b|^punctuation\.definition\.comment\b/, 'comment'],
  [/^string\.(?:regexp|regex)\b/, 'regexp'],
  [/^string\b.*\.link\b|^markup\.underline\.link\b/, 'link'],
  [/^string\b/, 'string'],
  [/^constant\.character\.escape\b/, 'string'],
  [/^constant\.numeric\b/, 'number'],
  [/^constant\.other\.color\b/, 'number'],
  [/^constant\.(?:language|other\.symbol)\b/, 'literal'],
  [/^support\.constant\.property-value\b/, ''],
  [/^entity\.other\.attribute-name\.class\b/, 'selector-class'],
  [/^entity\.other\.attribute-name\.id\b/, 'selector-id'],
  [/^entity\.other\.attribute-name\.pseudo/, 'selector-pseudo'],
  [/^entity\.other\.attribute-name\b/, 'attr'],
  [/^entity\.name\.tag\.(?:css|less|scss)\b/, 'selector-tag'],
  [/^entity\.name\.tag\.yaml\b/, 'attr'],
  [/^entity\.name\.tag\b/, 'name'],
  [/^(?:support\.type\.property-name\.json|meta\.object-literal\.key)\b/, 'attr'],
  [/^support\.type\.(?:vendored\.)?property-name\b/, 'attribute'],
  [/^entity\.name\.(?:function|method|type|class|namespace|section\.ini)\b/, 'title'],
  [/^(?:entity\.name\.section|markup\.heading)\b/, 'section'],
  [/^support\.(?:function|class|type|constant|variable)\b/, 'built_in'],
  [/^storage\.type\.(?:built-in|primitive|numeric|string|boolean)\b/, 'type'],
  [/^keyword\.operator\.(?:new|expression|logical\.python)\b/, 'keyword'],
  [/^keyword\.other\.unit\b/, 'number'],
  [/^keyword\.operator\b/, ''],
  [/^(?:keyword|storage)\b/, 'keyword'],
  [/^variable\.language\b/, 'keyword'],
  [/^variable\.(?:other\.(?:normal|special|bracket|positional)|scss|other\.php)\b/, 'variable'],
  [/^(?:meta\.diff\.(?:range|header|index)|meta\.preprocessor|punctuation\.definition\.tag)\b/, 'meta'],
  [/^markup\.inserted\b/, 'addition'],
  [/^markup\.(?:deleted)\b/, 'deletion'],
  [/^markup\.bold\b/, 'strong'],
  [/^markup\.italic\b/, 'emphasis'],
  [/^markup\.quote\b/, 'quote'],
  [/^markup\.inline\.raw\b/, 'code'],
];

// The innermost scope that says something wins. Code inside a string, such as
// an expression of a template, starts anew.
function className(scopes) {
  for (let i = scopes.length - 1; i > 0; --i) {
    if (/^meta\.(?:embedded|template\.expression)\b/.test(scopes[i])) return '';
    const found = classes.find(([pattern]) => pattern.test(scopes[i]));
    if (found) return found[1];
  }
  return '';
}

const escaped = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' };
const escape = text => text.replace(/[&<>"]/g, c => escaped[c]);

function markup(text, rows) {
  let html = '', open = '', offset = 0;
  const put = (part, name) => {
    if (name !== open) html += (open && '</span>') + (name && `<span class="hljs-${name}">`);
    open = name;
    html += escape(part);
  };
  for (const row of rows) {
    const start = offset;
    for (const [end, scopes] of row) {
      put(text.slice(offset, start + end), className(scopes));
      offset = start + end;
    }
    const line = /\r\n|\r|\n/y;
    line.lastIndex = offset;
    const feed = line.exec(text)?.[0] ?? '';
    // A changed line of a diff has a background, which ends with its line.
    put(feed, ['addition', 'deletion'].includes(open) ? '' : open);
    offset += feed.length;
  }
  put(text.slice(offset), '');
  return html + (open && '</span>');
}

const key = (language, text) => language + '\n' + text;

async function color(items) {
  for (const [name, { language, text }] of items) {
    let html;
    try {
      const rows = await commands.executeCommand('_markdown.syntaxScopes', language, text);
      if (rows) html = markup(text, rows);
    } catch { /* The block stays without colors. */ }
    cache.set(name, html);
    size += name.length;
    for (const [old] of cache) {
      if (size <= limit || old === name) break;
      cache.delete(old);
      size -= old.length;
    }
  }
}

/** Finds the colors that the last rendering missed, and tells if there are any. */
export async function colorMissing() {
  const items = wanted;
  wanted = new Map();
  if (items.size) work = work.then(() => color(items));
  const before = work;
  await before;
  return [...items.keys()].some(name => cache.get(name));
}

export default {
  getLanguage: name => /^[\w.+#-]{1,64}$/.test(name),
  highlight(text, { language }) {
    const name = key(language, text);
    if (cache.has(name)) {
      const value = cache.get(name);
      // The oldest blocks leave first.
      cache.delete(name);
      cache.set(name, value);
      return { value: value ?? escape(text) };
    }
    if (text.length <= 256 * 1024) wanted.set(name, { language, text });
    return { value: escape(text) };
  },
};
