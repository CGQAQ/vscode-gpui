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
  };
}

export function createDecorations({ docs, active, send }) {
  const types = new Set();
  const painted = new Set();
  const publish = update => send({ type: 'decorations', update });

  function set(path, key, ranges, fast) {
    const doc = docs.get(path);
    if (!doc || path !== active() || !types.has(key)) return;
    const spans = [];
    // Both upstream entry points use one-based UTF-16 positions. Bound each
    // publication even for an extension painting one decoration per character.
    for (let i = 0; i < ranges.length && spans.length < 100_000; i += fast ? 4 : 1) {
      const range = fast ? null : ranges[i].range;
      const span = fast
        ? [ranges[i], ranges[i + 1], ranges[i + 2], ranges[i + 3]]
        : [range.startLineNumber, range.startColumn, range.endLineNumber, range.endColumn];
      if (span.every(n => Number.isSafeInteger(n) && n > 0)) spans.push(span.map(n => n - 1));
    }
    if (spans.length) painted.add(key);
    else painted.delete(key);
    publish({ kind: 'set', path, key, version: doc.version, ranges: spans });
  }

  return {
    clear(path) {
      // The workbench has one visible text editor. When upstream removes it,
      // the editor's decorations go away, but the type can still be reused.
      if (!painted.size || !path || path !== active()) return;
      painted.clear();
      publish({ kind: 'clear', path });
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
        painted.delete(key);
        if (types.delete(key)) publish({ kind: 'dispose', key });
      },
      $trySetDecorations: (path, key, ranges) => set(path, key, ranges, false),
      $trySetDecorationsFast: (path, key, ranges) => set(path, key, ranges, true),
    },
  };
}
