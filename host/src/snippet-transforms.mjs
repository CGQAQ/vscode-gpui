import { Script } from 'node:vm';
import { FormatString, SnippetParser, Variable } from 'vs/editor/contrib/snippet/browser/snippetParser.js';

// A failed parse normally puts the literal template in the editor, which
// could silently replace the selected text. Handle escaped literals using
// the upstream tokenizer rather than searching the raw template for "$".
export class CheckedParser extends SnippetParser {
  hasTransforms = false;
  _parseTransform(parent) {
    const parsed = super._parseTransform(parent);
    if (parent instanceof Variable) {
      if (!parsed) throw new Error('Invalid snippet variable transform');
      if (parent.transform.regexp.source.length > 1024) throw new Error('Snippet pattern is too long');
      this.hasTransforms = true;
    }
    return parsed;
  }
}

// A single deadline covers every variable, match and formatter in a snippet,
// including catastrophic backtracking inside RegExp.exec. The script is
// constant: no template, selected text or expression is evaluated as JS.
const script = new Script('render()');
export function timedRender(render, deadline) {
  const timeout = deadline === undefined ? 100 : Math.ceil(deadline - performance.now());
  if (timeout <= 0) throw new Error('Snippet variable transform timed out');
  try {
    return script.runInNewContext({ render }, { timeout });
  } catch (error) {
    if (error.code === 'ERR_SCRIPT_EXECUTION_TIMEOUT') throw new Error('Snippet variable transform timed out');
    throw error;
  }
}

// Equivalent to Code - OSS Transform.resolve, but don't collect a global
// regexp's matches up front or allocate a huge replacement before checking it.
export function transformVariable({ regexp, children }, value, remaining) {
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
