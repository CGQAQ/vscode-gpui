import { Color } from 'vs/base/common/color.js';

// Encode only paint values. No image URLs, HTML, hover markdown or CSS reach
// the renderer. Theme colors are resolved against the active native theme.
function color(value) {
  if (typeof value?.id === 'string' && /^[\w.-]{1,128}$/.test(value.id)) return value.id;
  if (typeof value !== 'string' || value.length > 128) return;
  const css = value.trim().toLowerCase().replace(/,\s*\./g, ',0.');
  if (css.startsWith('#') && !/^#[a-f\d]+$/.test(css)) return;
  try {
    const parsed = Color.Format.CSS.parse(css);
    if (parsed) return Color.Format.CSS.formatHexA(parsed);
  } catch { /* Unsupported CSS is ignored. */ }
}

// The text that an extension writes before or after a range. A left margin
// becomes spaces, the editor has no other room there.
function note(attachment) {
  const text = attachment?.contentText;
  if (typeof text !== 'string' || !text.trim()) return;
  const [top, right = top, , left = right] = String(attachment.margin ?? '0').trim().split(/\s+/);
  const [, size, unit] = /^([\d.]+)(em|rem|ch|px)$/.exec(left) ?? [];
  const spaces = Math.min(12, Math.round((size ?? 0) * ({ px: 1 / 8, ch: 1 }[unit] ?? 2)));
  return ' '.repeat(spaces) + text.replace(/[\x00-\x1f\x7f]+/g, ' ').slice(0, 512);
}

function style(options, variant) {
  const get = name => variant?.[name] ?? options[name];
  const text = String(get('textDecoration') ?? '');
  return {
    background: color(get('backgroundColor')),
    foreground: color(get('color')),
    overview: color(get('overviewRulerColor')),
    gutter: !!get('gutterIconPath'),
    underline: /\bunderline\b/.test(text),
    wavy: /\bwavy\b/.test(text),
    strike: /\bline-through\b/.test(text),
    italic: get('fontStyle') === 'italic',
    bold: /^(?:bold|[6-9]00)$/.test(get('fontWeight')),
    ...notes(options, variant),
  };
}

const notes = (options, variant) => ({
  before: note(variant?.before ?? options.before), after: note(variant?.after ?? options.after),
});

export function createDecorations({ docs, fileTarget, send }) {
  const types = new Set();
  const painted = new Map();
  const publish = update => send({ type: 'decorations', update });

  function set(id, key, ranges, fast) {
    const target = fileTarget(id);
    if (!target || !types.has(key)) return;
    const doc = docs.get(target.path);
    const spans = [], own = [];
    // Both upstream entry points use one-based UTF-16 positions. Bound each
    // publication even for an extension painting one decoration per character.
    for (let i = 0; i < ranges.length && spans.length < 100_000; i += fast ? 4 : 1) {
      const range = fast ? null : ranges[i].range;
      const span = fast
        ? [ranges[i], ranges[i + 1], ranges[i + 2], ranges[i + 3]]
        : [range.startLineNumber, range.startColumn, range.endLineNumber, range.endColumn];
      if (!span.every(n => Number.isSafeInteger(n) && n > 0)) continue;
      spans.push(span.map(n => n - 1));
      const options = fast ? undefined : ranges[i].renderOptions;
      if (!options) continue;
      const texts = { dark: notes(options, options.dark), light: notes(options, options.light) };
      if ([texts.dark, texts.light].some(({ before, after }) => before ?? after)) own.push([spans.length - 1, texts]);
    }
    const keys = painted.get(id)?.keys ?? new Set();
    if (spans.length) keys.add(key);
    else keys.delete(key);
    if (keys.size) painted.set(id, { target, keys });
    else painted.delete(id);
    publish({ kind: 'set', ...target, key, version: doc.version, ranges: spans, ...own.length && { notes: own } });
  }

  return {
    clear(id) {
      // The tab can already be gone from the latest layout.
      const last = painted.get(id);
      if (painted.delete(id)) publish({ kind: 'clear', ...last.target });
    },
    services: {
      $registerTextEditorDecorationType(extensionId, key, options) {
        types.add(key);
        publish({
          kind: 'register', key, whole: !!options.isWholeLine,
          dark: style(options, options.dark), light: style(options, options.light),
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
