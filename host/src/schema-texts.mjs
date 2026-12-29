// The texts for people in schemas and declarations of settings.
const one = new Set(['title', 'description', 'markdownDescription', 'deprecationMessage', 'markdownDeprecationMessage',
  'errorMessage', 'patternErrorMessage', 'label', 'detail', 'documentation']);
const lists = new Set(['enumDescriptions', 'markdownEnumDescriptions', 'enumItemLabels']);
// What stands below them are values and not texts.
const values = new Set(['default', 'enum', 'examples', 'const', 'body', 'bodyText']);

/** Goes through all texts. `change` gets each of them and returns the one that stays. */
export function changeTexts(value, change) {
  if (Array.isArray(value)) for (const item of value) changeTexts(item, change);
  else if (value && typeof value === 'object') {
    for (const [key, item] of Object.entries(value)) {
      if (values.has(key)) continue;
      if (one.has(key) && typeof item === 'string') value[key] = change(item);
      else if (lists.has(key) && Array.isArray(item)) value[key] = item.map(text => typeof text === 'string' ? change(text) : text);
      else changeTexts(item, change);
    }
  }
  return value;
}

/** VS Code puts longer texts together from single lines. Some have a code word that `known` may not have. */
export const lines = (text, known) => text.split(/(\n+(?:- )?)/)
  .flatMap(line => known(line) ? [line] : line.split(/^(`[^`]+`: ?)/));

/** Texts in the language of a pack. `table` has their names, and `textsOf` what the pack has for a module. */
export function translator({ modules, texts }, textsOf) {
  const line = text => {
    const [module, name, ...values] = texts[text] ?? [];
    const found = module !== undefined && textsOf(modules[module])?.[name];
    if (typeof found !== 'string' || !found.trim()) return text;
    return found.replace(/\{(\d+)\}/g, (place, at) => values[at] ?? place);
  };
  const known = text => Object.hasOwn(texts, text);
  return text => known(text) ? line(text) : lines(text, known).map(part => known(part) ? line(part) : part).join('');
}
