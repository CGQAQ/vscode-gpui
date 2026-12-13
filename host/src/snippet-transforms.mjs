import { Script } from 'node:vm';
import { FormatString, SnippetParser, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';

// A failed parse normally puts the literal template in the editor, which
// could silently replace the selected text. Handle escaped literals using
// the upstream tokenizer rather than searching the raw template for "$".
export class CheckedParser extends SnippetParser {
  hasTransforms = false;
  _parseTransform(parent) {
    const parsed = super._parseTransform(parent);
    if (!parsed) throw new Error(parent instanceof Variable
      ? 'Invalid snippet variable transform' : 'Invalid snippet placeholder transform');
    if (parent.transform.regexp.source.length > 1024) throw new Error('Snippet pattern is too long');
    if (parent instanceof Variable) this.hasTransforms = true;
    return parsed;
  }
}

// A single deadline covers every variable, match and formatter in a snippet,
// including catastrophic backtracking inside RegExp.exec. The script is
// constant: no template, selected text or expression is evaluated as JS.
const script = new Script('render()');
export function timedRender(render, deadline, kind = 'variable') {
  const message = 'Snippet ' + kind + ' transform timed out';
  const timeout = deadline === undefined ? 100 : Math.ceil(deadline - performance.now());
  if (timeout <= 0) throw new Error(message);
  try {
    return script.runInNewContext({ render }, { timeout });
  } catch (error) {
    if (error.code === 'ERR_SCRIPT_EXECUTION_TIMEOUT') throw new Error(message);
    throw error;
  }
}

// Equivalent to Code - OSS Transform.resolve, but don't collect a global
// regexp's matches up front or allocate a huge replacement before checking it.
export function replaceMatches({ regexp, children }, value, remaining) {
  if (Buffer.byteLength(value) > 1024 * 1024) throw new Error('Snippet transform input exceeds 1 MiB');
  const chunks = [];
  function add(text) {
    if (!text) return;
    remaining -= Buffer.byteLength(text);
    if (remaining < 0) throw new Error('Expanded snippet exceeds 16 MiB');
    if (chunks.length >= 262144) throw new Error('Too many snippet replacement fragments');
    chunks.push(text);
  }
  function replace(match) {
    for (const child of children) {
      add(child instanceof FormatString ? child.resolve(match[child.index] || '') : child.toString());
    }
  }
  let cursor = 0, count = 0;
  regexp.lastIndex = 0;
  for (let match; (match = regexp.exec(value));) {
    if (++count > 65536) throw new Error('Too many snippet transform matches');
    add(value.slice(cursor, match.index));
    replace(match);
    cursor = match.index + match[0].length;
    if (!regexp.global) break;
    if (!match[0]) {
      // RegExp.exec does not advance for an empty match. Mirror replace's
      // AdvanceStringIndex, respecting astral characters in Unicode mode.
      regexp.lastIndex += (regexp.unicode || regexp.unicodeSets) && value.codePointAt(cursor) > 0xffff ? 2 : 1;
    }
  }
  if (!count && children.some(c => c instanceof FormatString && c.elseValue)) replace([]);
  else add(value.slice(cursor));
  const result = chunks.join('');
  if (!result.isWellFormed()) throw new Error('Invalid Unicode in snippet transform');
  return result;
}

// Bound the expanded size before materializing repeated indentation.
export function padLines(value, padding, limit) {
  if (!padding || !value.includes('\n')) return value;
  let size = Buffer.byteLength(value);
  for (let i = value.indexOf('\n'); i >= 0; i = value.indexOf('\n', i + 1)) {
    size += padding.length; // Only spaces and tabs.
    if (size > limit) throw new Error('Expanded snippet exceeds 16 MiB');
  }
  return value.replaceAll('\n', '\n' + padding);
}

// Keep the parsed replacement with the native snippet. This avoids a host
// cache whose entries could outlive closed tabs. Serializing the source as
// TextMate syntax again would lose flags and escaped replacement literals.
export function describeTransform({ regexp, children }, indent) {
  const format = children.map(child => {
    if (!(child instanceof FormatString)) return child.toString();
    const { index, shorthandName, ifValue, elseValue } = child;
    return { index, shorthandName, ifValue, elseValue };
  });
  return { pattern: regexp.source, flags: regexp.flags, format, indent };
}

export function transformPlaceholders({ session, fields }) {
  const reply = { type: 'snippetTransformed', session };
  try {
    if (!fields?.length || fields.length > 512) throw new Error('Invalid snippet transform batch');
    let remaining = 16 * 1024 * 1024;
    const values = timedRender(() => fields.map(({ text, transform }) => {
      const { pattern, flags, format, indent } = transform;
      if (pattern.length > 1024 || !/^[ \t]*$/.test(indent)) throw new Error('Invalid placeholder transform');
      const regexp = new RegExp(pattern, flags);
      const children = format.map(part => typeof part === 'string' ? part
        : new FormatString(part.index, part.shorthandName, part.ifValue, part.elseValue));
      const value = padLines(replaceMatches({ regexp, children }, text, remaining), indent, remaining);
      remaining -= Buffer.byteLength(value);
      return value;
    }), undefined, 'placeholder');
    return { ...reply, values };
  } catch (error) {
    return { ...reply, error: error.message };
  }
}
