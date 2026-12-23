import { editorQueries } from './editor-queries.mjs';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Color, RGBA } from 'vs/base/common/color.js';
import { Range } from 'vs/editor/common/core/range.js';
import { computeDefaultDocumentColors } from 'vs/editor/common/languages/defaultDocumentColorsComputer.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';

const presentations = '_executeColorPresentationProvider';

function validColor(color) {
  return Array.isArray(color) && color.length === 4 &&
    color.every(value => Number.isFinite(value) && value >= 0 && value <= 1);
}

function validRange(range, positions) {
  if (!Range.isIRange(range)) return false;
  try {
    return positions.offset(range.startLineNumber, range.startColumn) <
      positions.offset(range.endLineNumber, range.endColumn);
  } catch { return false; }
}

// Colors that any text can have, without an extension.
function plainColors({ text }, positions) {
  return computeDefaultDocumentColors({
    getValue: () => text,
    positionAt: offset => positions.getPosition(offset),
    // One line at a time, as in VS Code: a color can't go on in the next one.
    findMatches(regex) {
      const found = [];
      for (const line of text.matchAll(/[^\r\n]+/g)) {
        for (const match of line[0].matchAll(regex)) {
          match.index += line.index;
          found.push(match);
        }
      }
      return found;
    },
  }).map(({ range, color }) => ({ range, color: [color.red, color.green, color.blue, color.alpha] }));
}

function plainPresentations({ range, color: [red, green, blue, alpha] }) {
  const color = new Color(new RGBA(...[red, green, blue].map(value => Math.round(255 * value)), alpha));
  const css = Color.Format.CSS;
  return [css.formatRGB(color), css.formatHSL(color), css.formatHexA(color, true)]
    .map(label => ({ label, textEdit: { range, text: label } }));
}

function nativeItems(colors, limit) {
  const items = [];
  const seen = new Set();
  for (const { range, color: [red, green, blue, alpha] } of colors) {
    const { startLineNumber, startColumn, endLineNumber, endColumn } = range;
    const key = [startLineNumber, startColumn, endLineNumber, endColumn].join(':');
    if (seen.has(key)) continue;
    seen.add(key);
    items.push({
      range: {
        start: { line: startLineNumber - 1, character: startColumn - 1 },
        end: { line: endLineNumber - 1, character: endColumn - 1 },
      },
      color: { red, green, blue, alpha },
    });
    if (items.length === limit) break;
  }
  return items;
}

export function createDocumentColors({ ext, docs, activate, providers, send, configuration }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const queries = editorQueries(docs, send);
  const { fresh, cancel, invalidate, dismiss } = queries;

  function refresh() {
    cancel();
    send({ type: 'refreshDocumentColors', enabled: true });
  }

  async function query(doc, token, info) {
    await activate('onLanguage:' + doc.languageId);
    if (token.isCancellationRequested || !fresh(doc)) return [];
    const handles = providers(registry, doc);
    const positions = new EditPositions(doc.text);
    if (info && (!validColor(info.color) || !validRange(info.range, positions))) return [];
    const uri = resourceOf(doc.path);
    const lists = await Promise.all(handles.map(async handle => {
      try {
        const result = info
          ? await features.$provideColorPresentations(handle, uri, info, token)
          : await features.$provideDocumentColors(handle, uri, token);
        if (registry.has(handle) && Array.isArray(result)) return result;
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
    }));
    if (token.isCancellationRequested || !fresh(doc)) return [];
    const plain = documentSettings(configuration, doc).getValue('editor.defaultColorDecorators');
    // In VS Code this was once a switch.
    const never = plain === 'never' || plain === false;
    if (plain === 'always' || !never && !lists.some(Array.isArray)) {
      lists.push(info ? plainPresentations(info) : plainColors(doc, positions));
    }
    const items = lists.filter(Array.isArray).flat();
    if (info) return items.filter(item => typeof item?.label === 'string' && item.label);
    return items.filter(item => validColor(item?.color) && validRange(item.range, positions));
  }

  function request({ session, path, version }) {
    const reply = { type: 'documentColors', session, path, version, items: [] };
    return queries.request(reply, async (doc, token) => {
      const settings = documentSettings(configuration, doc);
      if (settings.getValue('editor.colorDecorators') === false) return;
      const configured = settings.getValue('editor.colorDecoratorsLimit');
      const limit = Number.isInteger(configured) ? Math.min(10000, Math.max(1, configured)) : 500;
      const colors = await query(doc, token);
      if (token.isCancellationRequested) return;
      colors.sort((a, b) => Range.compareRangesUsingStarts(a.range, b.range));
      return { items: nativeItems(colors, limit) };
    });
  }

  return {
    services: {
      $registerDocumentColorProvider(handle, selector) {
        registry.set(handle, selector);
        // Registration can be triggered by the pending query itself.
        send({ type: 'refreshDocumentColors', enabled: true });
      },
    },
    unregister(handle) {
      if (registry.delete(handle)) refresh();
    },
    request, cancel, refresh,
    dismiss, invalidate,
    api: new Set(['_executeDocumentColorProvider', presentations]),
    async execute(id, value, context) {
      const uri = URI.revive(id === presentations ? context?.uri : value);
      const doc = docs.at(uri);
      if (!doc) return [];
      const info = id === presentations ? { color: value, range: context.range } : undefined;
      return query(doc, CancellationToken.None, info);
    },
  };
}
