import { URI } from 'vs/base/common/uri.js';
import { FontStyle, StandardTokenType } from 'vs/editor/common/encodedTokenAttributes.js';
import builtin from './languages.json' with { type: 'json' };
import { documentSettings } from './settings.mjs';
import { EditPositions } from './text-edits.mjs';

const maxBytes = 2 * 1024 * 1024;
const styles = FontStyle.Italic | FontStyle.Bold | FontStyle.Underline | FontStyle.Strikethrough;
const types = new Set([StandardTokenType.Other, StandardTokenType.Comment, StandardTokenType.String, StandardTokenType.RegEx]);

// As in Code OSS, an exact registered language id wins over display names
// and aliases. The built-in modes also accept the short names used in fences.
function languageResolver(languages, extensions) {
  const aliases = new Map();
  for (const { id, extensions = [] } of builtin) {
    for (const name of extensions) aliases.set(name.replace(/^\./, '').toLowerCase(), id);
  }
  for (const { id, aliases: names = [] } of builtin) {
    for (const name of names) aliases.set(name.toLowerCase(), id);
  }
  for (const id of languages) if (typeof id === 'string') aliases.set(id.toLowerCase(), id);
  for (const extension of extensions) {
    for (const mode of extension.contributes?.languages ?? []) {
      if (typeof mode?.id !== 'string' || !Array.isArray(mode.aliases)) continue;
      for (const name of mode.aliases) {
        if (typeof name === 'string' && name.length <= 256) aliases.set(name.toLowerCase(), mode.id);
      }
    }
  }
  return name => languages.has(name) ? name : aliases.get(name.toLowerCase()) ?? name;
}

function validSource(source) {
  return typeof source === 'string' && source.length > 0 && source.length <= maxBytes &&
    source.isWellFormed() && Buffer.byteLength(source) <= maxBytes;
}

function unstyled(length) {
  return { tokens: length ? [{ length, foreground: 0, fontStyle: FontStyle.None }] : [], colorMap: [''] };
}

// SyntaxHighlightingResult covers every UTF-16 code unit exactly once,
// including line breaks. Reject an incomplete response as a whole.
function fullResult(source, result) {
  const { tokens, colorMap } = result ?? {};
  if (!Array.isArray(tokens) || tokens.length > 50_000 || !Array.isArray(colorMap) ||
      colorMap.length > 1024 || colorMap[0] !== '' ||
      colorMap.some((color, index) => index && (typeof color !== 'string' || !/^#[\da-f]{8}$/i.test(color)))) return;
  let offset = 0;
  for (const token of tokens) {
    const { length, foreground, fontStyle } = token ?? {};
    if (!Number.isSafeInteger(length) || length <= 0 ||
        !Number.isInteger(foreground) || foreground < 0 || foreground >= colorMap.length ||
        !Number.isInteger(fontStyle) || fontStyle < 0 || fontStyle > styles) return;
    offset += length;
    if (offset > source.length || /[\uDC00-\uDFFF]/.test(source[offset])) return;
  }
  if (offset === source.length) return { tokens, colorMap };
}

function syntaxRuns(rows, source) {
  const runs = [];
  let offset = 0;
  function add(length, role) {
    if (!length) return;
    if (runs.at(-1)?.[1] === role) runs.at(-1)[0] += length;
    else runs.push([length, role]);
    offset += length;
  }
  for (const row of rows) {
    for (const [start, end, role] of row) add(end - start, role);
    if (source[offset] === '\r') add(1, '');
    if (source[offset] === '\n') add(1, '');
  }
  if (offset === source.length && runs.length <= 50_000) return runs;
}

export function createSyntaxTokens({ request, languages, extensions = [], model, grammars, configuration }) {
  let resolve = languageResolver(languages, extensions);

  async function compute(source, name, position) {
    if (typeof name !== 'string' || !name || name.length > 256) return;
    const language = resolve(name);
    if (!language || language.length > 256 || !language.isWellFormed() || /[\0\r\n]/.test(language)) return;
    const settings = configuration && documentSettings(configuration, { languageId: language });
    const rows = await grammars.tokenize(language, source, undefined, settings?.getValue('editor.maxTokenizationLineLength'));
    if (rows && position) {
      const row = rows[position.line];
      const span = row?.find(([, end]) => end > position.character) ?? row?.at(-1);
      if (!span) return;
      const line = position.line + 1;
      return { type: span[3], range: { startLineNumber: line, startColumn: span[0] + 1,
        endLineNumber: line, endColumn: span[1] + 1 } };
    }
    // Let the native renderer apply the active palette and font styles.
    const runs = rows && syntaxRuns(rows, source);
    const reply = await request({ type: 'syntaxTokens', source, language, position, runs });
    if (reply.ok) return reply.value;
  }

  return {
    /** The names of languages again, because there are more extensions. */
    renew() { resolve = languageResolver(languages, extensions); },
    async scopes(name, source) {
      if (typeof name === 'string' && name && name.length <= 64 && validSource(source)) {
        return grammars.tokenize(resolve(name), source, undefined, undefined, true);
      }
    },

    /** The kind of the token at each place. The places have the order of the text. */
    async kinds(name, source, places) {
      const language = resolve(name);
      if (!validSource(source)) return;
      const rows = await grammars.tokenize(language, source, undefined, undefined);
      if (rows) return places.map(({ line, character }) => rows[line]?.find(([, end]) => end > character)?.[3]);
      const reply = await request({ type: 'syntaxTokens', source, language, places });
      return reply.ok ? reply.value ?? undefined : undefined;
    },

    async $computeFullSyntaxHighlighting(source, languageId) {
      if (typeof source !== 'string') return unstyled(0);
      if (!validSource(source)) return unstyled(source.length);
      return fullResult(source, await compute(source, languageId)) ?? unstyled(source.length);
    },

    // Let ExtHostLanguages supply its own Other/word range fallback whenever
    // the model is missing, changed while tokenizing or the result is invalid.
    async $tokensAtPosition(resource, { lineNumber, column }) {
      const uri = URI.revive(resource);
      const doc = model(uri);
      if (!doc || doc.expired) return;
      const { version } = doc;
      const text = doc.text ?? doc.source;
      const language = doc.languageId ?? doc.language;
      if (!validSource(text)) return;
      const crlf = doc.crlf ?? text.includes('\r\n');
      const source = crlf ? text.replace(/\r(?!\n)|(?<!\r)\n/g, '\r\n') : text.replace(/\r\n?/g, '\n');
      if (source !== text && !validSource(source)) return;
      const positions = new EditPositions(source);
      try { positions.offset(lineNumber, column); } catch { return; }
      const result = await compute(source, language, { line: lineNumber - 1, character: column - 1 });
      if (!types.has(result?.type) || model(uri) !== doc || doc.expired || doc.version !== version ||
          (doc.text ?? doc.source) !== text || (doc.languageId ?? doc.language) !== language) return;
      const range = result.range;
      if (range?.startLineNumber !== lineNumber || range.endLineNumber !== lineNumber ||
          range.startColumn > column || range.endColumn < column) return;
      try {
        positions.offset(lineNumber, range.startColumn);
        positions.offset(lineNumber, range.endColumn);
      } catch { return; }
      return { type: result.type, range };
    },
  };
}
