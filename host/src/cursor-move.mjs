// The pinned editor's core cursor commands have no command-palette entries.
// Word and word-part movements take no arguments, including the two
// legacy cursorWordPartStartLeft aliases registered by Code - OSS.
const directions = [
  'Left', 'Right', 'Up', 'Down', 'PageUp', 'PageDown', 'Home', 'End', 'LineStart', 'LineEnd', 'Top', 'Bottom',
  'WordLeft', 'WordRight', 'WordStartLeft', 'WordStartRight', 'WordEndLeft', 'WordEndRight',
  'WordAccessibilityLeft', 'WordAccessibilityRight', 'WordPartLeft', 'WordPartRight', 'WordPartStartLeft',
];
export const movementCommands = new Set([
  'cursorMove', ...directions.flatMap(name => ['cursor' + name, 'cursor' + name + 'Select']),
]);
const destinations = new Set([
  'left', 'right', 'up', 'down', 'prevBlankLine', 'nextBlankLine',
  'wrappedLineStart', 'wrappedLineEnd', 'wrappedLineColumnCenter',
  'wrappedLineFirstNonWhitespaceCharacter', 'wrappedLineLastNonWhitespaceCharacter',
  'viewPortTop', 'viewPortCenter', 'viewPortBottom', 'viewPortIfOutside',
]);
const units = new Set(['character', 'line', 'wrappedLine', 'halfLine', 'foldedLine']);

// The complete argument set for a transferred shortcut, in a stable order.
export function cursorMoveArgs(options) {
  if (!options || typeof options !== 'object' || Array.isArray(options)) return;
  const { to, by, value, select, noHistory, ...rest } = options;
  const flag = item => item === undefined || typeof item === 'boolean';
  if (Object.keys(rest).length || !destinations.has(to) || (by !== undefined && !units.has(by)) ||
      (value !== undefined && !(Number.isInteger(value) && value >= 0 && value <= 0x7fffffff)) ||
      !flag(select) || !flag(noHistory)) return;
  return Object.fromEntries(Object.entries({ to, by, value, select, noHistory }).filter(([, item]) => item !== undefined));
}

// Unknown destinations are no-ops. Unknown units and zero distances use the
// editor's defaults. Only copy recognized primitive fields across the bridge.
export async function moveCursor(id, options, doc, request) {
  const arg = key => options != null && Object.hasOwn(options, key) ? options[key] : undefined;
  const args = {};
  function copy(key, type) {
    const value = arg(key);
    if (value === undefined) return;
    if (typeof value !== type || (type === 'number' && (!Number.isInteger(value) || value < 0 || value > 0x7fffffff))) {
      throw new Error(`Invalid ${id} argument ${key}.`);
    }
    if (value !== 0) args[key] = value;
  }
  if (id === 'cursorMove') {
    if (options === undefined) return;
    if (typeof options !== 'object' || Array.isArray(options) || typeof arg('to') !== 'string') {
      throw new Error('Invalid cursorMove arguments.');
    }
    copy('to', 'string');
    copy('by', 'string');
    copy('value', 'number');
    copy('select', 'boolean');
    copy('noHistory', 'boolean');
    if (!destinations.has(args.to)) return;
    if (!units.has(args.by)) delete args.by;
  } else if (id.startsWith('cursorPage')) {
    copy('pageSize', 'number');
  } else if (id === 'cursorEnd' || id === 'cursorEndSelect') {
    copy('sticky', 'boolean');
  }
  if (doc?.path || doc?.uri) await request({
    type: 'editorCommand', command: id, path: doc.path, tabId: doc.tabId,
    uri: doc.uri?.toString(), model: doc.model, version: doc.version,
    args: Object.keys(args).length ? args : undefined,
  });
}
