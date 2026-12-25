import { editorQueries } from './editor-queries.mjs';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { Color, RGBA } from 'vs/base/common/color.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { computeDefaultDocumentColors } from 'vs/editor/common/languages/defaultDocumentColorsComputer.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';

const presentations = '_executeColorPresentationProvider';
/** Stands for the colors that are found in every language. */
const standard = -1;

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

/** The CSS colors of a text. The rules look at one line at a time. */
export function defaultColors(text) {
  const starts = [];
  const target = {
    getValue: () => text,
    positionAt(offset) {
      let [low, high] = [0, starts.length - 1];
      while (low < high) {
        const middle = Math.ceil((low + high) / 2);
        if (starts[middle] <= offset) low = middle;
        else high = middle - 1;
      }
      return { lineNumber: low + 1, column: offset - starts[low] + 1 };
    },
    findMatches(regex) {
      const found = [];
      let start = 0;
      for (const [part, line, end] of text.matchAll(/([^\r\n]*)(\r\n|\r|\n|$)/g)) {
        starts.push(start);
        if (/#|rgb|hsl/.test(line)) {
          for (const match of line.matchAll(regex)) {
            match.index += start;
            found.push(match);
          }
        }
        if (!end) break;
        start += part.length;
      }
      return found;
    },
  };
  return computeDefaultDocumentColors(target).map(({ range, color: { red, green, blue, alpha } }) =>
    ({ range, color: [red, green, blue, alpha] }));
}

/** How the default colors can be written. */
export function defaultPresentations({ range, color: [red, green, blue, alpha] }) {
  const { formatRGB, formatHSL, formatHexA } = Color.Format.CSS;
  const color = new Color(new RGBA(...[red, green, blue].map(value => Math.round(value * 255)), alpha));
  return [formatRGB(color), formatHSL(color), formatHexA(color, true)]
    .map(label => ({ label, textEdit: { range, text: label } }));
}

const position = (line, column) => ({ line: line - 1, character: column - 1 });

function nativeRange({ startLineNumber, startColumn, endLineNumber, endColumn }) {
  return { start: position(startLineNumber, startColumn), end: position(endLineNumber, endColumn) };
}

const nativeEdit = ({ range, text }) => ({ range: nativeRange(range), text: String(text ?? '') });

function nativeItems(colors, limit) {
  const items = [];
  const seen = new Set();
  for (const { range, color: [red, green, blue, alpha], provider } of colors) {
    const { startLineNumber, startColumn, endLineNumber, endColumn } = range;
    const key = [startLineNumber, startColumn, endLineNumber, endColumn].join(':');
    if (seen.has(key)) continue;
    seen.add(key);
    items.push({ range: nativeRange(range), color: { red, green, blue, alpha }, provider });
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

  async function query(doc, token, info, wanted) {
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
        if (registry.has(handle) && Array.isArray(result)) return result.map(item => ({ ...item, provider: handle }));
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
    }));
    if (token.isCancellationRequested || !fresh(doc)) return [];
    wanted ??= documentSettings(configuration, doc).getValue('editor.defaultColorDecorators');
    // In VS Code this was once a switch.
    if (wanted === false) wanted = 'never';
    if (wanted === 'always' || wanted !== 'never' && !lists.some(Boolean)) {
      const own = info ? defaultPresentations(info) : defaultColors(doc.text);
      lists.push(own.map(item => ({ ...item, provider: standard })));
    }
    const found = lists.filter(Boolean).flat();
    if (info) return found.filter(item => typeof item.label === 'string' && item.label);
    return found.filter(item => validColor(item.color) && validRange(item.range, positions));
  }

  function request({ session, path, version, view }) {
    const reply = { type: 'documentColors', session, path, version, items: [] };
    return queries.request(reply, async (doc, token) => {
      const settings = documentSettings(configuration, doc);
      if (settings.getValue('editor.colorDecorators') === false ||
        // The name of the setting before it was one for all languages.
        settings.getValue(doc.languageId)?.colorDecorators?.enable === false) return;
      const configured = settings.getValue('editor.colorDecoratorsLimit');
      const limit = Number.isInteger(configured) ? Math.min(1000000, Math.max(1, configured)) : 500;
      const colors = await query(doc, token);
      if (token.isCancellationRequested) return;
      colors.sort((a, b) => Range.compareRangesUsingStarts(a.range, b.range));
      return { items: nativeItems(colors, limit) };
    }, view);
  }

  /** The color that a selection is in, which can also be in a document that is not a file. */
  async function colorAt(doc, text, range) {
    const colors = doc ? await query(doc, CancellationToken.None, undefined, 'auto') : defaultColors(text ?? '');
    const here = colors.filter(item => Range.containsRange(item.range, range));
    return here.findLast(item => item.provider === here[0].provider);
  }

  /** The ways to write a color that somebody picks. Without a color, it starts with the one in the text. */
  async function present({ id, path, version, text, provider, range: { start, end }, color }) {
    let range = new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
    let own, found;
    try {
      const doc = docs.get(path)?.version === version ? docs.get(path) : undefined;
      if (!color) {
        own = await colorAt(doc, text, range);
        ({ range, color, provider = standard } = own ?? { range, color: [0, 0, 0, 1] });
      }
      if (provider === standard) found = defaultPresentations({ range, color });
      else if (doc && registry.has(provider)) {
        found = await features.$provideColorPresentations(provider, resourceOf(doc.path), { range, color }, CancellationToken.None);
      }
    } catch (error) { console.warn(error); }
    const items = (Array.isArray(found) ? found : []).filter(item => typeof item?.label === 'string').map(item => ({
      label: item.label, edit: item.textEdit && nativeEdit(item.textEdit),
      more: (item.additionalTextEdits ?? []).map(nativeEdit),
    }));
    const [red, green, blue, alpha] = color ?? [];
    send({ type: 'colorPresentations', id, items,
      found: own && { range: nativeRange(range), color: { red, green, blue, alpha }, provider } });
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
    request, present, cancel, refresh,
    dismiss, invalidate,
    api: new Set(['_executeDocumentColorProvider', presentations]),
    async execute(id, value, context) {
      const uri = URI.revive(id === presentations ? context?.uri : value);
      const doc = docs.at(uri);
      if (!doc) return [];
      const info = id === presentations ? { color: value, range: context.range } : undefined;
      const found = await query(doc, CancellationToken.None, info);
      return found.map(({ provider, ...item }) => item);
    },
  };
}
