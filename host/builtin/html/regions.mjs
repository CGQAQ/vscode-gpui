import { TextDocument, TokenType } from 'vscode-html-languageservice';

// Follow Code OSS embeddedSupport.ts. The HTML scanner, rather than a regex,
// determines which text belongs to an attribute, a raw-text tag or a comment.
export function regions(service, doc) {
  const scan = service.createScanner(doc.getText());
  const result = [];
  let tag, attribute, type, language, external, pending, raw;
  while (result.length < 4096) {
    const token = scan.scan();
    if (pending) {
      // The scanner omits empty script/style tokens. Keep their insertion
      // point so completion works between the opening and closing tags.
      if (token === TokenType.Script || token === TokenType.Styles) pending.end = scan.getTokenEnd();
      result.push(pending);
      pending = undefined;
    }
    if (token === TokenType.EOS) break;
    if (raw) {
      if (token === TokenType.EndTag && scan.getTokenText().toLowerCase() === raw) raw = undefined;
      continue;
    }
    if (token === TokenType.StartTag) {
      tag = scan.getTokenText().toLowerCase();
      attribute = type = language = '';
      external = false;
    } else if (token === TokenType.AttributeName) {
      attribute = scan.getTokenText().toLowerCase();
      if (attribute === 'src') external = true;
    } else if (token === TokenType.AttributeValue) {
      const value = scan.getTokenText();
      const quoted = value[0] === '"' || value[0] === "'";
      const start = scan.getTokenOffset() + Number(quoted);
      const end = scan.getTokenEnd() - Number(quoted && value.length > 1 && value.at(-1) === value[0]);
      if (attribute === 'style' || /^on\w+$/.test(attribute)) {
        result.push({
          start, end, attribute: true, quote: quoted ? value[0] : '',
          mode: attribute === 'style' ? 'css' : 'javascript',
        });
      } else if (attribute === 'type' || attribute === 'lang') {
        const name = doc.getText().slice(start, end).split(';', 1)[0].trim().toLowerCase();
        if (attribute === 'type') type = name;
        else language = name;
      }
      attribute = '';
    } else if (token === TokenType.StartTagClose && (tag === 'textarea' || tag === 'title')) {
      raw = tag;
    } else if (token === TokenType.StartTagClose && (tag === 'script' || tag === 'style')) {
      const start = scan.getTokenEnd();
      // Preserve opaque data blocks so markup completion never runs in JSON,
      // unsupported MIME types, third-party preprocessors or external scripts.
      let mode;
      if (tag === 'style') {
        if ((!type || type === 'text/css') && (!language || language === 'css')) mode = 'css';
      } else if (!external) {
        if (type === 'text/typescript' || (!type && ['ts', 'typescript'].includes(language))) mode = 'typescript';
        else if ((!type || /^(module|text\/babel|(application|text)\/(java|ecma)script)$/.test(type)) &&
          (!language || ['javascript', 'js'].includes(language))) mode = 'javascript';
      }
      pending = { start, end: start, mode, module: type === 'module' };
    }
  }
  return result;
}

// Browsers decode character references in attribute values. Joining two
// encoded ampersands must produce an actual && operator. Record each decoded
// character's original offset so all results include whole entities.
const entities = { '&quot;': '"', '&apos;': "'", '&gt;': '>', '&lt;': '<', '&amp;': '&' };
function decode(part, source) {
  if (!source.includes('&')) return source;
  const offsets = new Uint32Array(source.length + 1);
  let cursor = 0, original = 0;
  const result = source.replace(/&(?:quot|apos|gt|lt|amp|#(?:[xX][0-9a-fA-F]{1,6}|\d{1,7}));/g, (entity, start) => {
    let value = entities[entity];
    if (!value) {
      const code = Number(entity.slice(2, -1).replace(/^[xX]/, '0x'));
      if (!code || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff)) return entity;
      value = String.fromCodePoint(code);
    }
    while (original < start) offsets[cursor++] = original++;
    for (let i = 0; i < value.length; i++) offsets[cursor++] = original;
    original += entity.length;
    return value;
  });
  while (original <= source.length) offsets[cursor++] = original++;
  part.offsets = offsets.subarray(0, cursor);
  return result;
}

function lastBefore(count, test) {
  let low = 0, high = count;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (test(mid)) low = mid + 1;
    else high = mid;
  }
  return low - 1;
}

// A stylesheet completion can contain spaces or quotes. Keep those bytes
// inside the attribute even when its original value was unquoted.
export function attributeEdits(doc, parts, method, result) {
  function protect(edit) {
    if (!edit?.range || !edit.newText) return;
    const start = doc.offsetAt(edit.range.start);
    const part = parts[lastBefore(parts.length, i => parts[i].start <= start)];
    if (!part?.attribute || start > part.end) return;
    let text = edit.newText.replaceAll('&', '&amp;');
    if (part.quote) text = text.replaceAll(part.quote, part.quote === '"' ? '&quot;' : '&apos;');
    else if (/[\s"'=<>`]/.test(text)) {
      if (start === part.start && doc.offsetAt(edit.range.end) === part.end) {
        text = '"' + text.replaceAll('"', '&quot;') + '"';
      } else {
        text = text.replace(/[\s"'=<>`]/g, ch => '&#' + ch.charCodeAt(0) + ';');
      }
    }
    edit.newText = text;
  }
  if (method === 'complete' || method === 'presentations') result?.forEach(item => protect(item.textEdit));
  if (method === 'rename') result?.forEach(protect);
  if (method === 'actions') result?.forEach(item => item.edits.forEach(protect));
  return result;
}

// Concatenate only regions in this language. Keep a map of exact UTF-16
// offsets instead of copying the full page once per module. Synthetic text
// supplies context for inline declarations and isolates event handler locals.
export function project(doc, parts, mode) {
  const source = doc.getText();
  const chunks = [];
  let length = 0;
  for (const part of parts) {
    const prefix = part.attribute ? (mode === 'css' ? '__{' : ';(function(event){\n') : '';
    const suffix = part.attribute ? (mode === 'css' ? '}' : '\n});') : '';
    const raw = source.slice(part.start, part.end);
    const body = part.attribute ? decode(part, raw) : raw;
    part.length = body.length;
    part.base = length + prefix.length;
    chunks.push(prefix, body, suffix, '\n');
    length = part.base + body.length + suffix.length + 1;
  }
  if (parts[0].module) chunks.push('export {};');
  const text = chunks.join('');
  const embedded = TextDocument.create(doc.uri, mode, doc.version, text);

  function offset(pos) {
    const index = doc.offsetAt(pos);
    const part = parts.find(p => p.start <= index && index <= p.end);
    if (!part) return;
    const relative = index - part.start;
    return part.base + (part.offsets ? lastBefore(part.offsets.length, i => part.offsets[i] <= relative) : relative);
  }
  function range(start, length, diagnostic = false) {
    if (!Number.isSafeInteger(start) || !Number.isSafeInteger(length) || length < 0) return;
    const part = parts[lastBefore(parts.length, i => parts[i].base <= start)];
    if (!part) return;
    // Parsers sometimes point to the generated closing delimiter for an
    // unfinished expression. Show the error at the end of the user text.
    const end = part.base + part.length;
    if (diagnostic && (part.attribute || part.module) && (start === end || start === end + 1)) {
      const caret = doc.positionAt(part.end);
      return { start: caret, end: caret };
    }
    // Never let a replacement span two regions or touch a synthetic wrapper.
    if (start + length > end) return;
    const original = index => doc.positionAt(part.start + (part.offsets ? part.offsets[index] : index));
    const relative = start - part.base;
    return { start: original(relative), end: original(relative + length) };
  }
  return { embedded, text, offset, range };
}
