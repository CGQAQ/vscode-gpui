// What a module of Code - OSS uses for its texts. See build-words.mjs.
import * as english from 'vs/nls.js';
import { textsOf } from './words.mjs';

export function speaks(module) {
  const texts = textsOf(module);
  if (!texts) return english;
  const find = (name, text) => {
    const found = texts[typeof name === 'object' ? name.key : name];
    return typeof found === 'string' ? found : text;
  };
  return {
    localize: (name, text, ...values) => english.localize('', find(name, text), ...values),
    localize2: (name, text, ...values) => ({
      value: english.localize('', find(name, text), ...values), original: english.localize('', text, ...values),
    }),
  };
}
