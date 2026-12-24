// How the tokens of language servers look. The theme, the settings of the user
// and the types that extensions bring decide with the rules of VS Code, which
// know types, modifiers and languages.
import { getTokenClassificationRegistry } from 'vs/platform/theme/common/tokenClassificationRegistry.js';
import { ColorThemeData } from 'vs/workbench/services/themes/common/colorThemeData.js';

const registry = getTokenClassificationRegistry();
const selectors = { dark: 'vs-dark', light: 'vs', hcDark: 'hc-black', hcLight: 'hc-light' };
const kept = 4096;

const text = value => { if (typeof value !== 'string') throw new Error('Expected a text'); return value; };
const points = [
  ['semanticTokenTypes', ({ id, description, superType }) =>
    registry.registerTokenType(text(id), text(description), superType && text(superType))],
  ['semanticTokenModifiers', ({ id, description }) => registry.registerTokenModifier(text(id), text(description))],
  ['semanticTokenScopes', ({ language, scopes }) => {
    if (language) text(language);
    for (const [selector, list] of Object.entries(scopes)) {
      if (!Array.isArray(list)) throw new Error('Expected a list for ' + selector);
      const scopesToProbe = list.map(scope => text(scope).split(' '));
      registry.registerTokenStyleDefault(registry.parseTokenSelector(selector, language || undefined), { scopesToProbe });
    }
  }],
];

/** The types, modifiers and usual colors that extensions declare. */
export function declareTokens(extensions, report) {
  for (const [point, declare] of points) for (const extension of extensions) {
    const items = extension.contributes?.[point];
    for (const item of Array.isArray(items) ? items : []) {
      try { declare(item ?? {}); } catch (error) {
        report(extension.identifier.value + ': `contributes.' + point + '` has a mistake. ' + error.message);
      }
    }
  }
}

// The window has a color for each of these, for example if a rule only says
// that something is bold.
const usual = { class: 'type', interface: 'type', enum: 'type', struct: 'type', typeParameter: 'type', namespace: 'type',
  method: 'function', macro: 'function', member: 'function', decorator: 'function', event: 'property', parameter: 'variable', label: 'variable',
  enumMember: 'constant', operator: 'keyword', modifier: 'keyword', regexp: 'string',
  ...Object.fromEntries(['keyword', 'string', 'number', 'function', 'type', 'comment', 'variable', 'property'].map(name => [name, name])) };

/** The nearest type that the window knows. */
function nearest(type) {
  for (const id of registry.getTypeHierarchy(type)) if (Object.hasOwn(usual, id)) return usual[id];
}

export function createTokenStyles() {
  let theme, last, names = new Map();
  return {
    /**
     * `rules` has the colors for the scopes of grammars, `semantic` pairs of a
     * selector and its style. Answers whether something is different now.
     */
    setTheme({ id, kind, highlighting, rules, semantic = [], customized }) {
      const next = JSON.stringify([id, kind, highlighting, rules, semantic, customized]);
      if (next === last) return false;
      last = next;
      names = new Map();
      theme = ColorThemeData.createLoadedEmptyTheme(selectors[kind] ?? 'vs-dark', id);
      theme.themeSemanticHighlighting = !!highlighting;
      theme.themeTokenColors = rules;
      for (const [selector, style] of semantic) theme.readSemanticTokenRules({ [selector]: style });
      theme.semanticTokenRules = theme.customSemanticTokenRules;
      theme.setCustomSemanticTokenColors(customized && typeof customized === 'object' ? customized : undefined);
      return true;
    },
    get highlighting() { return theme?.semanticHighlighting ?? true; },
    /** What the window calls this look: numbers for the font, and a color. */
    name(type, modifiers, language) {
      const key = JSON.stringify([type, modifiers, language]);
      if (!names.has(key)) {
        if (names.size === kept) names.clear();
        const style = theme?.getTokenStyleMetadata(type, modifiers, language);
        const color = style?.foreground ? theme.tokenColorMap[style.foreground] : undefined;
        const font = style ? !!style.italic | !!style.bold << 1 | !!style.underline << 2 | !!style.strikethrough << 3 : 0;
        const plain = nearest(type);
        names.set(key, color || font ? '@tm/' + font.toString(16) + '/' + (color ?? plain ?? '') : plain ?? type);
      }
      return names.get(key);
    },
  };
}
