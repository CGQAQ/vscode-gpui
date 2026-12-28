import { readFileSync, realpathSync, statSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, parse as parsePath, relative, resolve, sep } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { parse as parsePlist } from 'vs/workbench/services/themes/common/plistParser.js';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { themeDocument } from './theme-document.mjs';
import { documentSettings } from './settings.mjs';
import { declareTokens } from './token-styles.mjs';
import { migrateThemeSettingsId } from 'vs/workbench/services/themes/common/workbenchThemeService.js';
import bundled from './theme-rules.json' with { type: 'json' };

const kinds = new Map([['vs', 'light'], ['vs-dark', 'dark'], ['hc-light', 'hcLight'], ['hc-black', 'hcDark']]);
export const roles = new Map([
  ['keyword', 'keyword'], ['storage', 'keyword'], ['string', 'string'], ['comment', 'comment'],
  ['constant.numeric', 'number'], ['constant', 'constant'], ['support.function', 'function'],
  ['entity.name.function', 'function'], ['entity.name.type', 'type'], ['entity.name.class', 'type'],
  ['support.type', 'type'], ['support.class', 'type'], ['variable.other.property', 'property'],
  ['variable', 'variable'], ['entity.other.attribute-name', 'property'], ['meta.object-literal.key', 'property'],
]);

// The window tells more parts apart. Until the exact colors arrive, and in
// large files, it paints them with these.
const parts = new Map([...roles,
  ['keyword.control', 'keyword.control'], ['keyword.operator', 'operator'], ['storage', 'storage'], ['storage.type', 'storage'],
  ['storage.modifier', 'storage.modifier'], ['string.regexp', 'string.regex'], ['constant.language', 'boolean'],
  ['constant.character.escape', 'string.escape'], ['support.function', 'function.builtin'], ['support.type', 'type.builtin'],
  ['support.class', 'type.builtin'], ['entity.name.tag', 'tag'], ['entity.other.attribute-name', 'attribute'],
  ['meta.object-literal.key', 'property.key'], ['variable.language', 'variable.language'],
  ['variable.parameter', 'variable.parameter'], ['markup.heading', 'title'], ['markup.quote', 'quote'],
]);

function color(value) {
  if (typeof value !== 'string' || !/^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(value)) return;
  return value.length > 5 ? value : '#' + [...value.slice(1)].map(ch => ch + ch).join('');
}

// Only the flat fallback palette is published with the theme picker. Keep
// the original ordered selectors for the host's TextMate registry.
const selectors = new WeakMap(), highlighting = new WeakMap(), semantics = new WeakMap();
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
        const role = parts.get(scope);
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

// As ColorThemeData does it: what is only for some themes comes last.
function customizedRules(theme, id, { defaults, userLocal, workspace }) {
  const rules = [...(selectors.get(theme) ?? [])];
  function add(values) {
    if (!values || typeof values !== 'object') return;
    for (const [name, scope] of Object.entries(groups)) {
      const value = values[name];
      if (value) tokenColors([{ scope, settings: typeof value === 'string' ? { foreground: value } : value }], rules);
    }
    tokenColors(values.textMateRules, rules);
  }
  const all = defaults.merge(userLocal, workspace).getValue('editor.tokenColorCustomizations') ?? {}, own = {};
  const isOwn = pattern => {
    const head = pattern.startsWith('*'), tail = pattern.endsWith('*');
    const part = pattern.slice(+head, tail ? -1 : undefined);
    if (pattern === '*') return true;
    if (!part || /[\[\]*]/.test(part)) return false;
    return head ? tail ? id.includes(part) : id.endsWith(part)
      : tail ? id.startsWith(part) : id === migrateThemeSettingsId(part);
  };
  for (const [key, entry] of Object.entries(all)) {
    if (!key.startsWith('[') || !key.endsWith(']') || !key.slice(1, -1).split('][').some(isOwn)) continue;
    for (const [name, value] of Object.entries(entry ?? {})) {
      if (Array.isArray(own[name]) && Array.isArray(value)) own[name] = own[name].concat(value);
      else if (value) own[name] = value;
    }
  }
  add(all);
  add(own);
  return rules;
}

// `draft` is the text of an editor. It can be newer than the file.
function readTheme(root, file, theme, stack = [], draft) {
  const path = draft === undefined ? realpathSync(file) : file;
  const local = relative(root, path);
  if (local === '..' || local.startsWith('..' + sep) || isAbsolute(local)) throw new Error('Theme file is outside the extension');
  if (stack.includes(path) || stack.length >= 16) throw new Error('Circular or excessive theme includes');
  if (draft === undefined) {
    const meta = statSync(path);
    if (!meta.isFile() || meta.size > 8 * 1024 * 1024) throw new Error('Invalid or oversized theme file');
  }
  const text = (draft ?? readFileSync(path, 'utf8')).replace(/^\uFEFF/, '');
  const errors = [];
  const data = text.trimStart().startsWith('<') ? parsePlist(text) : parse(text, errors, { allowTrailingComma: true });
  if (!data || errors.length) throw new Error('Invalid theme data');
  if (data.semanticHighlighting === true) highlighting.set(theme, true);
  const load = name => readTheme(root, resolve(dirname(path), name), theme, [...stack, path]);
  if (typeof data.include === 'string') load(data.include);
  if (typeof data.tokenColors === 'string') load(data.tokenColors);
  else tokenColors(data.tokenColors ?? data.settings, selectors.get(theme), theme);
  for (const [key, value] of Object.entries(data.colors ?? {})) {
    if (/^[\w.-]+$/.test(key) && color(value)) theme.colors[key] = color(value);
  }
  for (const [token, value] of Object.entries(data.semanticTokenColors ?? {})) {
    semantics.get(theme).push([token, value]);
    const role = { class: 'type', interface: 'type', method: 'function' }[token] ?? token;
    const foreground = color(value?.foreground ?? value);
    if (typeof role === 'string' && foreground) theme.tokens[role] = foreground;
  }
  return data;
}

// A theme file has a type of its own, but the extension that brings it
// decides. Without both the background tells.
function draftKind(type, colors) {
  const named = { ...Object.fromEntries(kinds), dark: 'dark', light: 'light', hc: 'hcDark', hcDark: 'hcDark', hcLight: 'hcLight' }[type];
  const [r, g, b] = (colors['editor.background']?.slice(1, 7).match(/../g) ?? []).map(part => parseInt(part, 16));
  return named ?? (r * 299 + g * 587 + b * 114 >= 128000 ? 'light' : 'dark');
}

export function createThemes({ extensions, ext, settings, send, semanticTokens, open }) {
  const items = [];
  function add(list) {
    declareTokens(list, text => send({ type: 'output', text }));
    for (const extension of list) {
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
          semantics.set(theme, []);
          readTheme(root, resolve(root, entry.path), theme);
          items.push(theme);
        } catch (error) {
          send({ type: 'output', text: extension.identifier.value + ' theme: ' + error.message });
        }
      }
    }
  }
  add(extensions);
  const value = key => {
    const { workspace, userLocal } = settings.configuration;
    return workspace.getValue(key) ?? userLocal.getValue(key);
  };
  // Only the editor knows what the system looks like.
  const detects = () => value('window.autoDetectColorScheme') === true;
  const preference = () => {
    const selected = value('workbench.colorTheme');
    return typeof selected === 'string' && !detects() ? selected : undefined;
  };
  const defaultId = 'Dark 2026', draftId = 'theme file', draftSource = 'Theme file';
  const find = id => items.find(theme => theme.id === id) ?? items.find(theme => theme.label === id);
  let activeId = defaultId;
  let activeSyntaxRevision;
  let selected = preference();
  function applyRules() {
    const theme = items.find(t => t.id === activeId), own = theme ? undefined : bundled[activeId];
    const rules = customizedRules(theme, activeId, settings.configuration);
    return semanticTokens.setTheme({
      id: activeId, kind: theme?.kind ?? own?.kind, highlighting: theme ? highlighting.get(theme) : own?.highlighting,
      rules: [...own?.rules ?? [], ...rules], semantic: semantics.get(theme) ?? Object.entries(own?.semantic ?? {}),
      customized: documentSettings(settings.configuration, {}).getValue('editor.semanticTokenColorCustomizations'),
    }, rules);
  }
  return {
    async initialize() {
      // The window may follow the system instead of the setting.
      const [name = selected, shown] = JSON.parse(process.env.CODE_GPUI_COLOR_THEME ?? '[]');
      const id = migrateThemeSettingsId(name ?? defaultId);
      const item = Object.hasOwn(bundled, id) ? { id, kind: bundled[id].kind } : find(name);
      activeId = item?.id ?? defaultId;
      const kind = item?.kind ?? shown ?? 'dark';
      if (kind !== 'dark') await ext.ExtHostTheming.$onColorThemeChange(kind);
      if (applyRules()) semanticTokens.refresh();
    },
    /** Themes of extensions that came later. */
    add(list) {
      const before = items.length;
      add(list);
      if (items.length > before) this.publish();
      // They can name kinds of tokens for all themes.
      if (applyRules()) semanticTokens.refresh();
    },
    publish() { send({ type: 'themes', items, selected }); },
    refresh() {
      // The configuration listener also refreshes native token requests.
      if (applyRules()) ext.ExtHostLanguages.$acceptSyntaxHighlightingThemeChanged().catch(console.warn);
      const next = preference();
      if (next === selected) return;
      selected = next;
      if (!detects() && (next ?? defaultId) !== activeId) send({ type: 'themes', items, selected: next ?? defaultId });
    },
    // Show a theme without choosing it. Extensions name one of the installed
    // themes, and get the value for the setting.
    show(extension, id) {
      const owner = typeof extension === 'string' ? extension : extension?.publisher + '.' + extension?.name;
      const theme = items.find(item => item.source.toLowerCase() === owner.toLowerCase() && (typeof id !== 'string' || item.id === id));
      if (theme) send({ type: 'previewTheme', id: theme.id });
      return theme?.id;
    },
    // The same for the text of a theme file.
    preview({ path, name, text }) {
      const theme = { id: draftId, label: name, source: draftSource, colors: Object.create(null), tokens: Object.create(null) };
      selectors.set(theme, []);
      semantics.set(theme, []);
      try {
        const folder = path ? realpathSync(dirname(path)) : resolve('/');
        const data = readTheme(parsePath(folder).root, join(folder, basename(path ?? name)), theme, [], text);
        const listed = extensions.flatMap(extension => (Array.isArray(extension.contributes?.themes) ? extension.contributes.themes : [])
          .filter(entry => typeof entry?.path === 'string' && resolve(extension.extensionLocation.fsPath, entry.path) === path));
        theme.kind = kinds.get(listed[0]?.uiTheme) ?? draftKind(data.type, theme.colors);
      } catch (error) {
        return void send({ type: 'message', level: 'error', text: 'Could not preview ' + name + '. ' + error.message });
      }
      const old = items.findIndex(item => item.id === draftId);
      items.splice(old < 0 ? items.length : old, 1, theme);
      send({ type: 'themes', items, selected });
      send({ type: 'previewTheme', id: draftId });
      if (activeId === draftId && applyRules()) semanticTokens.refresh();
    },
    async generate({ kind, colors }) {
      const own = customizedRules(items.find(theme => theme.id === activeId), activeId, settings.configuration);
      await open(themeDocument(kind, colors, [...bundled[activeId]?.rules ?? [], ...own]), 'jsonc');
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
