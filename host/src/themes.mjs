import { readFileSync, realpathSync, statSync } from 'node:fs';
import { dirname, isAbsolute, relative, resolve, sep } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { parse as parsePlist } from 'vs/workbench/services/themes/common/plistParser.js';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';

const kinds = new Map([['vs', 'light'], ['vs-dark', 'dark'], ['hc-light', 'hcLight'], ['hc-black', 'hcDark']]);
export const roles = new Map([
  ['keyword', 'keyword'], ['storage', 'keyword'], ['string', 'string'], ['comment', 'comment'],
  ['constant.numeric', 'number'], ['constant', 'constant'], ['support.function', 'function'],
  ['entity.name.function', 'function'], ['entity.name.type', 'type'], ['entity.name.class', 'type'],
  ['support.type', 'type'], ['support.class', 'type'], ['variable.other.property', 'property'],
  ['variable', 'variable'], ['entity.other.attribute-name', 'property'], ['meta.object-literal.key', 'property'],
]);

function color(value) {
  if (typeof value !== 'string' || !/^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(value)) return;
  return value.length > 5 ? value : '#' + [...value.slice(1)].map(ch => ch + ch).join('');
}

// Only the flat fallback palette is published with the theme picker. Keep
// the original ordered selectors for the host's TextMate registry.
const selectors = new WeakMap();
function tokenColors(rules, target, theme) {
  if (!Array.isArray(rules)) return;
  for (const rule of rules) {
    if (target.length >= 4096) break;
    const foreground = color(rule?.settings?.foreground);
    if (!rule?.scope) {
      if (!theme) continue;
      const background = color(rule?.settings?.background);
      if (foreground) theme.colors['editor.foreground'] = foreground;
      if (background) theme.colors['editor.background'] = background;
      continue;
    }
    const font = rule.settings?.fontStyle;
    const fontStyle = typeof font === 'string' && font.length < 128 &&
      /^(?:(?:bold|italic|underline|strikethrough)\b|\s)*$/.test(font) ? font.trim() : undefined;
    if (!foreground && fontStyle === undefined) continue;
    for (const list of Array.isArray(rule.scope) ? rule.scope : [rule.scope]) {
      if (typeof list !== 'string' || list.length > 8192) continue;
      for (const text of list.split(',')) {
        const scope = text.trim().replace(/\s+/g, ' ');
        if (!scope || scope.length > 512 || scope.split(' ').length > 32) continue;
        if (target.length >= 4096) return;
        target.push({ scope, settings: { foreground, fontStyle } });
        // A language suffix or a parent selector must never recolor the
        // corresponding role in every other language.
        const role = roles.get(scope);
        if (theme && role && foreground) theme.tokens[role] = foreground;
      }
    }
  }
}

const groups = {
  comments: ['comment', 'punctuation.definition.comment'],
  strings: ['string', 'meta.embedded.assembly'],
  keywords: ['keyword - keyword.operator', 'keyword.control', 'storage', 'storage.type'],
  numbers: ['constant.numeric'],
  types: ['entity.name.type', 'entity.name.class', 'support.type', 'support.class'],
  functions: ['entity.name.function', 'support.function'],
  variables: ['variable', 'entity.name.variable'],
};

function customizedRules(theme, id, { userLocal, workspace }) {
  const rules = [...(selectors.get(theme) ?? [])];
  function add(values) {
    if (!values || typeof values !== 'object') return;
    for (const [name, scope] of Object.entries(groups)) {
      const value = values[name];
      if (value) tokenColors([{ scope, settings: typeof value === 'string' ? { foreground: value } : value }], rules);
    }
    tokenColors(values.textMateRules, rules);
  }
  const layers = [userLocal, workspace].map(layer => layer.getValue('editor.tokenColorCustomizations'));
  for (const values of layers) add(values);
  for (const values of layers) {
    for (const [key, entry] of Object.entries(values ?? {})) {
      if (!key.startsWith('[') || !key.endsWith(']')) continue;
      if (key.slice(1, -1).split('][').some(pattern => {
        const head = pattern.startsWith('*'), tail = pattern.endsWith('*');
        const part = pattern.slice(+head, tail ? -1 : undefined);
        if (pattern === '*') return true;
        if (!part || /[\[\]*]/.test(part)) return false;
        return head ? tail ? id.includes(part) : id.endsWith(part)
          : tail ? id.startsWith(part) : id === part;
      })) add(entry);
    }
  }
  return rules;
}

function readTheme(root, file, theme, stack = []) {
  const path = realpathSync(file);
  const local = relative(root, path);
  if (local === '..' || local.startsWith('..' + sep) || isAbsolute(local)) throw new Error('Theme file is outside the extension');
  if (stack.includes(path) || stack.length >= 16) throw new Error('Circular or excessive theme includes');
  const meta = statSync(path);
  if (!meta.isFile() || meta.size > 8 * 1024 * 1024) throw new Error('Invalid or oversized theme file');
  const text = readFileSync(path, 'utf8').replace(/^\uFEFF/, '');
  const errors = [];
  const data = text.trimStart().startsWith('<') ? parsePlist(text) : parse(text, errors, { allowTrailingComma: true });
  if (!data || errors.length) throw new Error('Invalid theme data');
  const load = name => readTheme(root, resolve(dirname(path), name), theme, [...stack, path]);
  if (typeof data.include === 'string') load(data.include);
  if (typeof data.tokenColors === 'string') load(data.tokenColors);
  else tokenColors(data.tokenColors ?? data.settings, selectors.get(theme), theme);
  for (const [key, value] of Object.entries(data.colors ?? {})) {
    if (/^[\w.-]+$/.test(key) && color(value)) theme.colors[key] = color(value);
  }
  for (const [token, value] of Object.entries(data.semanticTokenColors ?? {})) {
    const role = { class: 'type', interface: 'type', method: 'function' }[token] ?? token;
    const foreground = color(value?.foreground ?? value);
    if (typeof role === 'string' && foreground) theme.tokens[role] = foreground;
  }
}

export function createThemes({ extensions, ext, settings, send, semanticTokens }) {
  const items = [];
  for (const extension of extensions) {
    const entries = extension.contributes?.themes;
    if (!Array.isArray(entries)) continue;
    const root = extension.extensionLocation.fsPath;
    for (const entry of entries) {
      try {
        const kind = kinds.get(entry?.uiTheme);
        const label = entry?.label || entry?.id;
        const id = entry?.id || label;
        if (!kind || typeof label !== 'string' || typeof id !== 'string') throw new Error('Invalid theme contribution');
        const theme = { id, label, kind, source: extension.identifier.value, colors: Object.create(null), tokens: Object.create(null) };
        selectors.set(theme, []);
        readTheme(root, resolve(root, entry.path), theme);
        items.push(theme);
      } catch (error) {
        send({ type: 'output', text: extension.identifier.value + ' theme: ' + error.message });
      }
    }
  }
  const preference = () => {
    const { workspace, userLocal } = settings.configuration;
    const key = 'workbench.colorTheme';
    const selected = workspace.getValue(key) ?? userLocal.getValue(key);
    return typeof selected === 'string' ? selected : undefined;
  };
  const defaultId = 'Default Dark Modern';
  let activeId = defaultId;
  let activeSyntaxRevision;
  let selected = preference();
  function applyRules() {
    const theme = items.find(t => t.id === activeId);
    const rules = customizedRules(theme, activeId, settings.configuration);
    return semanticTokens.setTheme(rules);
  }
  return {
    async initialize() {
      const item = items.find(theme => theme.id === selected || theme.label === selected);
      if (item || ['Default Light Modern', 'Light Modern'].includes(selected)) {
        activeId = item?.id ?? 'Default Light Modern';
        await ext.ExtHostTheming.$onColorThemeChange(item?.kind ?? 'light');
      }
      if (applyRules()) semanticTokens.refresh();
    },
    publish() { send({ type: 'themes', items, selected }); },
    refresh() {
      // The configuration listener also refreshes native token requests.
      if (applyRules()) ext.ExtHostLanguages.$acceptSyntaxHighlightingThemeChanged().catch(console.warn);
      const next = preference();
      if (next === selected) return;
      selected = next;
      if ((next ?? defaultId) !== activeId) send({ type: 'themes', items, selected: next ?? defaultId });
    },
    async apply({ id, kind, persist, syntaxRevision }) {
      const changed = activeId !== id;
      const revision = typeof syntaxRevision === 'string' ? syntaxRevision : undefined;
      const paletteChanged = revision !== undefined && activeSyntaxRevision !== undefined && revision !== activeSyntaxRevision;
      if (changed || revision !== undefined) activeSyntaxRevision = revision;
      if (changed) {
        activeId = id;
        if (applyRules()) semanticTokens.refresh();
        await ext.ExtHostTheming.$onColorThemeChange(kind);
      }
      if (changed || paletteChanged) await ext.ExtHostLanguages.$acceptSyntaxHighlightingThemeChanged();
      if (persist && id !== preference()) {
        await settings.service.$updateConfigurationOption(ConfigurationTarget.USER, 'workbench.colorTheme', id);
      }
    },
  };
}
