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

// Tree-sitter presents a smaller set of capture roles than TextMate. Prefer
// explicit semantic colors over matching general TextMate foreground rules.
function tokenColors(rules, theme) {
  if (!Array.isArray(rules)) return;
  for (const rule of rules) {
    const foreground = color(rule?.settings?.foreground);
    if (!rule?.scope) {
      const background = color(rule?.settings?.background);
      if (foreground) theme.colors['editor.foreground'] = foreground;
      if (background) theme.colors['editor.background'] = background;
      continue;
    }
    if (!foreground) continue;
    for (const scope of String(rule.scope).split(',').map(s => s.trim())) {
      if (scope.includes(' ')) continue;
      for (const [name, role] of roles) {
        if (scope === name || scope.startsWith(name + '.')) {
          theme.tokens[role] = foreground;
          break;
        }
      }
    }
  }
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
  else tokenColors(data.tokenColors ?? data.settings, theme);
  for (const [key, value] of Object.entries(data.colors ?? {})) {
    if (/^[\w.-]+$/.test(key) && color(value)) theme.colors[key] = color(value);
  }
  for (const [token, value] of Object.entries(data.semanticTokenColors ?? {})) {
    const role = { class: 'type', interface: 'type', method: 'function' }[token] ?? token;
    const foreground = color(value?.foreground ?? value);
    if (typeof role === 'string' && foreground) theme.tokens[role] = foreground;
  }
}

export function createThemes({ extensions, ext, settings, send }) {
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
  return {
    async initialize() {
      if (!selected) return;
      const item = items.find(theme => theme.id === selected || theme.label === selected);
      if (item || ['Default Light Modern', 'Light Modern'].includes(selected)) {
        activeId = item?.id ?? 'Default Light Modern';
        await ext.ExtHostTheming.$onColorThemeChange(item?.kind ?? 'light');
      }
    },
    publish() { send({ type: 'themes', items, selected }); },
    refresh() {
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
        await ext.ExtHostTheming.$onColorThemeChange(kind);
      }
      if (changed || paletteChanged) await ext.ExtHostLanguages.$acceptSyntaxHighlightingThemeChanged();
      if (persist && id !== preference()) {
        await settings.service.$updateConfigurationOption(ConfigurationTarget.USER, 'workbench.colorTheme', id);
      }
    },
  };
}
