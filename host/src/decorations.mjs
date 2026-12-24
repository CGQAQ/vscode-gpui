import { contentStyle, rangeStyle } from './decoration-styles.mjs';
import { hoverPart } from './hovers.mjs';

// The texts and pictures beside a range. The cascade of VS Code: what a range
// says itself wins, except over what its type has for this kind of theme.
function beside(type, own, theme) {
  const [before, after] = ['before', 'after'].map(side =>
    contentStyle([type[side], own?.[side], type[theme]?.[side], own?.[theme]?.[side]]));
  return { ...before && { before }, ...after && { after } };
}

/** What hovers over the ranges say. Many of them often say the same. */
function collectHovers() {
  const known = new Map(), hovers = [], said = [];
  return {
    add(range, message) {
      const key = JSON.stringify(message);
      if (!known.has(key)) {
        const contents = hoverPart([message].flat())?.contents;
        known.set(key, contents && hovers.push(contents) - 1);
      }
      if (known.get(key) !== undefined) said.push([range, known.get(key)]);
    },
    result: () => said.length ? { hovers, said } : {},
  };
}

// Encode only paint values. No HTML, scripts or addresses in the network reach
// the renderer. Theme colors are resolved against the active native theme.
export function createDecorations({ docs, target: find, send }) {
  const types = new Map();
  const painted = new Map();
  const publish = update => send({ type: 'decorations', update });

  /** What ranges say themselves. Many of them often say the same. */
  function collect(options) {
    const known = new Map(), looks = [], own = [];
    return {
      add(range, renderOptions) {
        const key = JSON.stringify(renderOptions);
        if (!known.has(key)) {
          const [dark, light] = ['dark', 'light'].map(theme => beside(options, renderOptions, theme));
          const speaks = [dark, light].some(({ before, after }) => before ?? after);
          known.set(key, speaks ? looks.push({ dark, light }) - 1 : undefined);
        }
        if (known.get(key) !== undefined) own.push([range, known.get(key)]);
      },
      result: () => own.length ? { looks, own } : {},
    };
  }

  function set(id, key, ranges, fast) {
    const target = find(id);
    if (!target || !types.has(key)) return;
    const version = target.compared ?? docs.get(target.path).version;
    const spans = [], contents = collect(types.get(key)), hovers = collectHovers();
    // Both upstream entry points use one-based UTF-16 positions. Bound each
    // publication even for an extension painting one decoration per character.
    for (let i = 0; i < ranges.length && spans.length < 100_000; i += fast ? 4 : 1) {
      const range = fast ? null : ranges[i].range;
      const span = fast
        ? [ranges[i], ranges[i + 1], ranges[i + 2], ranges[i + 3]]
        : [range.startLineNumber, range.startColumn, range.endLineNumber, range.endColumn];
      if (!span.every(n => Number.isSafeInteger(n) && n > 0)) continue;
      spans.push(span.map(n => n - 1));
      if (fast) continue;
      const { renderOptions, hoverMessage } = ranges[i];
      if (renderOptions) contents.add(spans.length - 1, renderOptions);
      if (hoverMessage) hovers.add(spans.length - 1, hoverMessage);
    }
    const keys = painted.get(id)?.keys ?? new Set();
    if (spans.length) keys.add(key);
    else keys.delete(key);
    if (keys.size) painted.set(id, { target, keys });
    else painted.delete(id);
    publish({ kind: 'set', ...target, key, version, ranges: spans, ...contents.result(), ...hovers.result() });
  }

  return {
    clear(id) {
      // The tab can already be gone from the latest layout.
      const last = painted.get(id);
      if (painted.delete(id)) publish({ kind: 'clear', ...last.target });
    },
    services: {
      $registerTextEditorDecorationType(extensionId, key, options) {
        types.set(key, options);
        const style = (theme, other) =>
          ({ ...rangeStyle(options, options[theme], options[other]), ...beside(options, undefined, theme) });
        publish({
          kind: 'register', key, whole: !!options.isWholeLine, behavior: options.rangeBehavior ?? 0,
          lane: options.overviewRulerLane || 2, dark: style('dark', 'light'), light: style('light', 'dark'),
        });
      },
      $removeTextEditorDecorationType(key) {
        for (const [id, { keys }] of painted) {
          keys.delete(key);
          if (!keys.size) painted.delete(id);
        }
        if (types.delete(key)) publish({ kind: 'dispose', key });
      },
      $trySetDecorations: (id, key, ranges) => set(id, key, ranges, false),
      $trySetDecorationsFast: (id, key, ranges) => set(id, key, ranges, true),
    },
  };
}
