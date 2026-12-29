// Writes down which text comes from which module, while the schemas are made.
// See build-schemas.mjs and build-words.mjs.
import * as english from 'vs/nls.js';

/** Texts in English with their module, their name there, and the names in them. */
export const noted = new Map();

export function speaks(module) {
  const note = (name, text, values) => {
    if (!noted.has(text)) noted.set(text, [module, typeof name === 'object' ? name.key : name, ...values.map(String)]);
    return text;
  };
  return {
    localize: (name, text, ...values) => note(name, english.localize(name, text, ...values), values),
    localize2: (name, text, ...values) => {
      const both = english.localize2(name, text, ...values);
      note(name, both.value, values);
      return both;
    },
  };
}
