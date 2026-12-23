import { isDeepStrictEqual } from 'node:util';
import { createScanner, parse, parseTree, SyntaxKind } from 'vs/base/common/json.js';
import { isMacintosh, platform, Platform } from 'vs/base/common/platform.js';
import { cursorMoveArgs } from './cursor-move.mjs';
import { shortcutKeys } from './shortcut-keys.mjs';

const limit = 1024;
const ascii = (value, length) => typeof value === 'string' && value.length <= length && /^[\x20-\x7e]*$/.test(value);

function list(text) {
  const errors = [];
  const entries = parse(text.trim() || '[]', errors, { allowTrailingComma: true });
  if (errors.length || !Array.isArray(entries)) throw new Error('Invalid keyboard shortcuts');
  return entries;
}

// Arguments can hold commands, snippets or credentials. Only cursorMove has a
// closed set of values. Everything else with arguments stays out of a transfer.
function rule(entry) {
  const { key, command, when, args } = entry ?? {};
  const keys = ascii(key, 64) ? shortcutKeys(key) : undefined;
  const value = { key: String(key).trim().toLowerCase().replace(/ +/g, ' '), command };
  if (when != null && when !== '') value.when = when;
  if (args != null) value.args = (command === 'cursorMove' && cursorMoveArgs(args)) || args;
  return {
    keys, value, id: JSON.stringify([keys ?? String(key), command, value.when, value.args]),
    eligible: !!keys && typeof command === 'string' && /^-?\w[\w.:/@-]{0,127}$/.test(command) &&
      (value.when === undefined || ascii(when, 256)) &&
      (args == null || (command === 'cursorMove' && !!cursorMoveArgs(args))),
  };
}

// The last matching rule wins. Repeats of an earlier rule have no effect.
function rules(text) {
  const all = list(text).map(rule);
  if (all.length > limit) throw new Error('Too many keyboard shortcuts');
  const last = new Map(all.map((item, index) => [item.id, index]));
  return all.filter((item, index) => last.get(item.id) === index);
}

const body = file => file.text?.replace(/^\uFEFF/, '') ?? '';

function describe({ command, when, args }) {
  return (command.startsWith('-') ? 'remove ' + command.slice(1) : command) +
    (args ? ' ' + JSON.stringify(args) : '') + (when ? ' when ' + when : '');
}

// Modifier keys differ between macOS and other systems. Never guess a mapping.
export function decodeShortcuts(resource) {
  if (typeof resource.keybindings !== 'string') {
    if (resource.keybindings == null) return;
    throw new Error('Invalid keyboard shortcuts');
  }
  const compatible = [Platform.Mac, Platform.Linux, Platform.Windows].includes(resource.platform) &&
    (resource.platform === Platform.Mac) === isMacintosh;
  return { rules: rules(resource.keybindings.replace(/^\uFEFF/, '')), compatible };
}

export function encodeShortcuts(values) {
  return JSON.stringify({ keybindings: JSON.stringify(values, null, 4), platform });
}

export function shortcutRows(file, incoming) {
  const local = rules(body(file));
  // Skip a rule already in effect. If a later local rule claims the same keys
  // and the profile orders them differently, offer it again to move it last.
  const present = (item, index) => {
    const at = local.findIndex(other => other.id === item.id);
    return at >= 0 && local.slice(at + 1).every(later => later.keys !== item.keys ||
      incoming.rules.slice(index + 1).some(other => other.id === later.id));
  };
  const offered = incoming ? incoming.rules.filter((item, index) => !present(item, index)) : local;
  const rows = offered.filter(item => item.eligible).map(({ value }) => ({
    shortcut: true, file, value, label: 'Shortcut ' + value.key, description: describe(value),
  }));
  return { rows, omitted: offered.length - rows.length };
}

// Append to the closing bracket so comments stay next to their own entries.
export function appendShortcuts(file, values) {
  const bom = file.text?.startsWith('\uFEFF') ? '\uFEFF' : '';
  const raw = body(file);
  const text = raw.trim() ? raw : '[\n]\n';
  const eol = text.includes('\r\n') ? '\r\n' : '\n';
  const expected = [...list(text), ...values];
  const root = parseTree(text);
  const close = root.offset + root.length - 1;
  const last = root.children.at(-1);
  let head = text.slice(0, close);
  if (last) {
    const end = last.offset + last.length;
    const scanner = createScanner(text, true);
    scanner.setPosition(end);
    if (scanner.scan() !== SyntaxKind.CommaToken) head = head.slice(0, end) + ',' + head.slice(end);
  }
  if (!head.endsWith('\n')) head += eol;
  const next = head + values.map(value => '    ' + JSON.stringify(value)).join(',' + eol) + eol + text.slice(close);
  if (!isDeepStrictEqual(list(next), expected)) throw new Error('Profile update would change other shortcuts');
  return bom + next;
}
