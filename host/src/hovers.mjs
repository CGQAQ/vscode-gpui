import { codicon } from './extensions.mjs';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { Range } from 'vs/editor/common/core/range.js';

const none = CancellationToken.None;
// The longest definition that a hover shows completely.
const previewLines = 8;

const asRange = r => ({
  start: { line: r.startLineNumber - 1, character: r.startColumn - 1 },
  end: { line: r.endLineNumber - 1, character: r.endColumn - 1 },
});

// Links that start commands work only in text that its extension trusts.
function trusted(value) {
  if (typeof value === 'boolean') return value;
  const ids = value?.enabledCommands;
  return Array.isArray(ids) ? ids.filter(id => typeof id === 'string') : false;
}

/** The letters of the icons in a text that may have some. */
function iconsIn({ value, supportThemeIcons }) {
  const names = supportThemeIcons ? value.match(/\$\([a-z\d-]+(?:~[a-z]+)?\)/gi) ?? [] : [];
  const icons = names.map(name => codicon(name)).filter(Boolean).map(({ iconId, icon }) => [iconId, icon]);
  return icons.length ? { icons: Object.fromEntries(icons) } : undefined;
}

/** One entry of a hover, whatever it comes from. */
export function hoverPart(contents, range, more) {
  contents = contents.filter(text => text?.value?.trim())
    .map(text => ({ value: text.value, commands: trusted(text.isTrusted), ...iconsIn(text) }));
  return contents.length ? { contents, range: range && asRange(range), ...more } : undefined;
}

const indentation = line => line.search(/\S/) + 1;

/** The source of a definition, without the indentation that all of it has. */
export function definitionPreview(text, range) {
  const lines = text.replace(/^\uFEFF/, '').split(/\r\n|\n|\r/);
  const first = range.startLineNumber;
  if (first < 1 || first > lines.length) return '';
  let { startColumn, endLineNumber: last, endColumn } = range;
  if (last - first >= previewLines) {
    const indent = indentation(lines[first - 1]);
    let end = first + 1;
    for (; end < Math.min(lines.length, first + previewLines); end++) {
      if (indentation(lines[end - 1]) === indent) break;
    }
    [startColumn, last, endColumn] = [1, end + 1, 1];
  }
  if (last > lines.length) [last, endColumn] = [lines.length, Infinity];
  const shown = lines.slice(first - 1, last);
  if (last > first) shown.push(shown.pop().slice(0, endColumn - 1));
  else shown[0] = shown[0].slice(0, endColumn - 1);
  let least = indentation(lines[first - 1]);
  for (let line = first + 1; line < last; line++) least = Math.min(least, indentation(lines[line - 1]));
  shown[0] = shown[0].slice(startColumn - 1);
  return shown.join('\n').replace(new RegExp(`^\\s{${Math.max(0, least - 1)}}`, 'gm'), '').trim();
}

export function createHovers({ features, send }) {
  // Extensions keep a hover until it is released, to show more or less of it.
  const held = new Map();
  let last = 0;

  function hold(lookup, handle, uri, pos, hover) {
    const key = ++last;
    const part = hoverPart(hover.contents, hover.range, {
      key, more: hover.canIncreaseVerbosity === true, less: hover.canDecreaseVerbosity === true,
    });
    if (part) held.set(key, { lookup, handle, uri, pos, id: hover.id });
    else drop(handle, hover.id);
    return part;
  }

  function drop(handle, id) {
    features.$releaseHover(handle, id).catch(console.warn);
  }

  return {
    async provide(lookup, handles, uri, pos, token, partial) {
      const parts = [];
      let waiting = handles.length;
      const shown = () => parts.filter(Boolean);
      await Promise.all(handles.map(async (handle, index) => {
        try {
          const hover = await features.$provideHover(handle, uri, pos, undefined, token);
          if (!hover) return;
          if (token.isCancellationRequested) drop(handle, hover.id);
          else parts[index] = hold(lookup, handle, uri, pos, hover);
        } catch (error) {
          // One faulty extension must not hide the answers of others.
          if (!token.isCancellationRequested) console.warn(error);
        } finally {
          waiting--;
          if (waiting && parts[index] && !token.isCancellationRequested) partial(shown());
        }
      }));
      return shown();
    },
    release({ id }) {
      for (const [key, hover] of held) {
        if (hover.lookup !== id) continue;
        held.delete(key);
        drop(hover.handle, hover.id);
      }
    },
    async verbosity({ key, delta }) {
      const old = held.get(key);
      if (!old) return;
      const { handle, uri, pos, lookup } = old;
      let hover;
      try {
        const context = { verbosityRequest: { verbosityDelta: delta, previousHover: { id: old.id } } };
        hover = await features.$provideHover(handle, uri, pos, context, none);
      } catch (error) {
        console.warn(error);
      }
      if (hover && held.get(key) !== old) return drop(handle, hover.id);
      const part = hover && hold(lookup, handle, uri, pos, hover);
      if (part) {
        held.delete(key);
        drop(handle, old.id);
      }
      send({ type: 'hoverChanged', key, hover: part });
    },
    unregister(handle) {
      for (const [key, hover] of held) if (hover.handle === handle) held.delete(key);
    },
  };
}

/** Where a definition is, or how many there are. */
export async function definitionHover(results, word, read) {
  if (!word || !results.length) return;
  const origin = results.map(result => result.originSelectionRange).filter(Boolean);
  const range = origin.length ? origin.reduce((a, b) => Range.plusRange(a, b)) : word;
  if (results.length > 1) {
    return hoverPart([{ value: `Click to show ${results.length} definitions\\.` }], range);
  }
  const { text, language } = await read(results[0].uri) ?? {};
  const preview = text && definitionPreview(text, results[0].range);
  if (!preview) return;
  const fence = '`'.repeat(Math.max(3, ...[...preview.matchAll(/`+/g)].map(([ticks]) => ticks.length + 1)));
  return hoverPart([{ value: `${fence}${language ?? ''}\n${preview}\n${fence}` }], range);
}
