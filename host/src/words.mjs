// The texts of this host in the language of a pack. The window names the file
// with the texts of the app before any other module makes one of its own.
import { readFileSync, statSync } from 'node:fs';
import names from './words.json' with { type: 'json' };

/** The packs of VS Code have about two megabytes. */
const MOST = 16 * 1024 * 1024;

const object = value => value && typeof value === 'object' && !Array.isArray(value) ? value : undefined;

function read(path) {
  try {
    if (statSync(path).size > MOST) return;
    return object(object(JSON.parse(readFileSync(path, 'utf8').replace(/^\uFEFF/, '')))?.contents);
  } catch (error) {
    console.warn('Could not read the language pack. ' + error.message);
  }
}

const file = process.env.CODE_GPUI_LANGUAGE_FILE;
const contents = file ? read(file) : undefined;

/** Whether there is a pack with texts. */
export const isForeign = !!contents;
/** What a pack has for one module of Code OSS, by the names in it. */
export const textsOf = module => object(contents?.[module]);

/** Without the marks for the letters of menus: `&&File` and `文件(&&F)`. */
const unmarked = text => text.replace(/\(&&.\)|&&(?=.)/gu, '');
/** As both write a text: without marks for keys, with three dots, and names without numbers. */
const shape = text => unmarked(text).replaceAll('…', '...').replace(/\{\d+\}/g, '{}');
/** The numbers of the names in a text such as `Rename {0} to {1}`. */
const places = text => [...text.matchAll(/\{(\d+)\}/g)].map(([, number]) => number);

/** Finds the own texts by their words. `table` has their names in Code OSS. */
export function speaker(table, contents) {
  const known = new Map();
  for (const [text, all] of Object.entries(contents ? table.words : {})) {
    const found = all.map(([module, name]) => contents[table.modules[module]]?.[name])
      .filter(other => typeof other === 'string' && other.trim()).map(unmarked);
    const votes = text => found.filter(other => other === text).length;
    // Most of the names of a text mean the same.
    const best = found.reduce((best, other) => votes(other) > votes(best) ? other : best, found[0]);
    if (best) known.set(shape(text), { places: places(text), best });
  }
  return (text, ...values) => {
    const { places, best } = known.get(shape(typeof text === 'string' ? text : text.join('{}'))) ?? {};
    if (typeof text === 'string') return best ?? text;
    if (!best) return String.raw({ raw: text }, ...values);
    return best.replace(/\{(\d+)\}/g, (_, number) => String(values[places.indexOf(number)] ?? ''));
  };
}

/**
 * A text for people, as in say('Deny') or say`Manage '${name}'`. Run
 * `npm run words` after a new one.
 */
export const say = speaker(names, contents);
