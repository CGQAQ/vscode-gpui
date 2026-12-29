// The names that Code OSS gives to the texts which this app has in the same
// words. A language pack only knows these names. Run `npm run words --prefix
// host` after changing texts of the app or the pinned release.
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import typescript from 'typescript';
import { source } from './code-oss.mjs';
import { lines } from './src/schema-texts.mjs';

const app = join(import.meta.dirname, '../src');
export const target = join(app, 'workbench/locale/words.json');
const host = join(import.meta.dirname, 'src');
export const hostTarget = join(host, 'words.json');
export const settingsTarget = join(app, 'workbench/locale/settings.json');

/** As both write a text: without marks for keys, and with three dots. */
export const plain = text => text.replace(/\(&&\w\)|&&(?=.)/g, '').replaceAll('…', '...');
/** The same sentence with other names in it. */
const shape = text => text.replace(/\{[^{}]*\}/g, '{}');

function files(dir, wanted, found = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) files(path, wanted, found);
    else if (wanted(path)) found.push(path);
  }
  return found.sort();
}

/** Every text of a source file of Code OSS with its name there. */
export function named(text) {
  const found = [];
  const tree = typescript.createSourceFile('a.ts', text, typescript.ScriptTarget.Latest, false);
  const string = node => node && typescript.isStringLiteralLike(node) ? node.text : undefined;
  const visit = node => {
    if (typescript.isCallExpression(node)) {
      const callee = node.expression;
      const name = typescript.isPropertyAccessExpression(callee) ? callee.name.text : callee.text;
      const [first, second] = node.arguments;
      if (/^localize2?$/.test(name ?? '') && string(second) !== undefined) {
        const own = first.properties?.find(property => property.name?.text === 'key');
        const key = string(first) ?? string(own?.initializer);
        if (key) found.push([key, string(second)]);
      }
    }
    typescript.forEachChild(node, visit);
  };
  visit(tree);
  return found;
}

/**
 * Every text of an extension of Code OSS with its key. An extension has no
 * names for its texts: the key is the text, followed by its comments.
 */
export function bundled(text) {
  const found = [];
  const tree = typescript.createSourceFile('a.ts', text, typescript.ScriptTarget.Latest, true);
  const string = node => node && typescript.isStringLiteralLike(node) ? node.text : undefined;
  const add = (message, comment, first) => {
    if (message === undefined) return;
    const key = comment ? message + '/' + comment : message;
    found.push([key, message]);
    // The app draws the icon in front of the text itself.
    if (message.startsWith('{0} ') && first && /icon|\$\(/i.test(first.getText())) found.push([key, message.slice(4)]);
  };
  const visit = node => {
    if (typescript.isCallExpression(node) && /(^|\.)l10n\.t$/.test(node.expression.getText())) {
      const [first, second] = node.arguments;
      if (first && typescript.isObjectLiteralExpression(first)) {
        const part = name => first.properties.find(property => property.name?.text === name)?.initializer;
        const comment = part('comment'), args = part('args');
        add(string(part('message')), string(comment) ?? comment?.elements?.map(string).join(''), args?.elements?.[0]);
      } else add(string(first), undefined, second);
    }
    typescript.forEachChild(node, visit);
  };
  visit(tree);
  return found;
}

/** The texts between quotes in a source file of the app, without its tests. */
export function quoted(text) {
  const code = text.split(/#\[cfg\(test\)\]\r?\nmod tests \{/)[0];
  return [...code.matchAll(/(?<![\w'])"((?:\\[^]|[^"\\])*)"/g)].map(([, raw]) => raw
    .replace(/\\\r?\n\s*/g, '')
    .replace(/\\(?:u\{([\da-f]+)\}|(.))/gi, (_, code, letter) =>
      code ? String.fromCodePoint(parseInt(code, 16)) : { n: '\n', t: '\t', r: '\r', 0: '\0' }[letter] ?? letter));
}

/** The texts of the extension host: say('Deny') and say`Manage '${name}'`. */
export function said(text) {
  const found = [];
  const tree = typescript.createSourceFile('a.mjs', text, typescript.ScriptTarget.Latest, false);
  const visit = node => {
    if (typescript.isCallExpression(node) && node.expression.text === 'say') {
      const [first] = node.arguments;
      if (first && typescript.isStringLiteralLike(first)) found.push(first.text);
    } else if (typescript.isTaggedTemplateExpression(node) && node.tag.text === 'say') {
      const { head, templateSpans: spans } = node.template;
      if (head) found.push(head.text + spans.map(({ literal }, at) => '{' + at + '}' + literal.text).join(''));
    }
    typescript.forEachChild(node, visit);
  };
  visit(tree);
  return found;
}

/** Commands of the host, such as `Accounts: Manage Accounts`. The window lists them. */
export const commands = text => [...text.matchAll(/'([A-Z][a-z]+: [A-Z][^'\n]+)'/g)].map(([, title]) => title);

/** The titles in `menus/table.txt`. */
export const titled = table => [...table.matchAll(/^[^#|\n]*\|[^|\n]*\|([^|\n]*)/gm)].map(([, title]) => title.trim());

/** Which names the texts of the app have. */
export function match(texts, known) {
  const loud = new Map();
  const shapes = new Map();
  for (const text of known.keys()) {
    loud.set(text.toUpperCase(), text);
    if (/\{\d\}/.test(text)) shapes.set(shape(text), text);
  }
  const words = new Map();
  const add = text => {
    if (!/\p{L}{2}/u.test(text.replace(/\{[^{}]*\}/g, ''))) return false;
    if (known.has(text)) return words.set(text, known.get(text));
    if (shapes.has(shape(text))) {
      const other = shapes.get(shape(text));
      return words.set(other, known.get(other));
    }
    // Headers are written in capital letters.
    if (text === text.toUpperCase() && loud.has(text)) return words.set(text, known.get(loud.get(text)));
    return false;
  };
  for (const text of texts.map(plain)) {
    if (add(text) || add(text.replaceAll('Code GPUI', '{0}'))) continue;
    const at = text.indexOf(': ');
    if (at > 0 && add(text.slice(at + 2))) add(text.slice(0, at));
  }
  return new Map([...words].sort(([a], [b]) => a < b ? -1 : 1));
}

/** The lines of a text for an empty view. One with a link only is a button. */
export function parts(text) {
  const lines = text.split('\n');
  if (lines.length < 2 || !text.includes('](command:')) return [];
  return lines.map((line, at) => [at, /^\[([^\]]+)\]\([^)]+\)$/.exec(line)?.[1] ?? line]).filter(([, line]) => line && !line.includes(']('));
}

/** Adds the texts of the extensions that are a part of Code OSS. */
function extend(known, folder) {
  const add = (module, key, value) => {
    const english = plain(value);
    if (!known.has(english)) known.set(english, []);
    const names = known.get(english);
    if (!names.some(name => name[0] === module && name[1] === key)) names.push([module, key]);
  };
  for (const { name } of readdirSync(folder, { withFileTypes: true }).filter(entry => entry.isDirectory()).sort((a, b) => a.name < b.name ? -1 : 1)) {
    const manifest = join(folder, name, 'package.nls.json'), source = join(folder, name, 'src');
    if (existsSync(manifest)) {
      for (const [key, value] of Object.entries(JSON.parse(readFileSync(manifest, 'utf8')))) {
        const text = value.message ?? value;
        add(`vscode.${name}/package`, key, text);
        for (const [at, line] of parts(text)) add(`vscode.${name}/package`, key + '\n' + at, line);
      }
    }
    if (!existsSync(source)) continue;
    for (const path of files(source, path => path.endsWith('.ts') && !/[\\/]test[\\/]/.test(path))) {
      for (const [key, value] of bundled(readFileSync(path, 'utf8'))) add(`vscode.${name}/bundle`, key, value);
    }
  }
}

/** The names in Code OSS for the texts of the window and for those of the host. */
export function read(folder, extensions) {
  const known = new Map();
  for (const path of files(folder, path => path.endsWith('.ts') && !/[\\/]test[\\/]/.test(path))) {
    const text = readFileSync(path, 'utf8');
    if (!text.includes('localize')) continue;
    const module = 'vs/' + relative(folder, path).replaceAll(sep, '/').slice(0, -3);
    for (const [key, value] of named(text)) {
      const english = plain(value);
      if (!known.has(english)) known.set(english, []);
      const names = known.get(english);
      if (!names.some(name => name[0] === module && name[1] === key)) names.push([module, key]);
    }
  }
  const smoke = /[\\/]workbench[\\/]smoke(?:[\\/]|\.rs$)/;
  const own = files(host, path => path.endsWith('.mjs')).map(path => readFileSync(path, 'utf8'));
  const texts = files(app, path => path.endsWith('.rs') && !smoke.test(path))
    .flatMap(path => quoted(readFileSync(path, 'utf8')))
    .concat(titled(readFileSync(join(app, 'workbench/menus/table.txt'), 'utf8')), own.flatMap(commands));
  const words = { host: match(own.flatMap(said), known) };
  extend(known, extensions);
  return { ...words, window: match(texts, known) };
}

// Their sentences would be wrong here: they name another program or a service
// that this one never asks.
const foreign = /\bMicrosoft\b|\bVS ?Code\b|\bVisual Studio\b/;
// Or they leave out what is different here.
const ownWords = new Set(['editor.wrappingIndent', 'extensions.verifySignature', 'network.meteredConnection', 'task.allowAutomaticTasks']);

/**
 * The descriptions of the settings that the window has. `table` is the one of
 * build-schemas.mjs, and `git` has the settings of the Git extension with its
 * texts in `gitTexts`.
 */
export function described(names, settings, table, git, gitTexts) {
  const modules = [], number = name => modules.includes(name) ? modules.indexOf(name) : modules.push(name) - 1;
  const known = text => Object.hasOwn(table.texts, text);
  // Texts of Code OSS by their names, and between them what is the same in all languages.
  const pieces = text => {
    const all = known(text) ? [text] : lines(text, known).filter(Boolean);
    if (foreign.test(text) || !all.some(known)) return;
    return all.map(piece => {
      if (!known(piece)) return piece;
      const [module, ...rest] = table.texts[piece];
      return [number(table.modules[module]), ...rest];
    });
  };
  const named = text => {
    const name = /^%(.+)%$/.exec(text)?.[1], english = gitTexts[name]?.message ?? gitTexts[name];
    return english && !foreign.test(english) ? [[number('vscode.git'), name]] : undefined;
  };
  const row = (schema, pieces) => {
    const help = schema.markdownDescription ?? schema.description, notes = schema.markdownEnumDescriptions ?? schema.enumDescriptions;
    const choices = (schema.enum ?? []).flatMap((value, at) => {
      const note = notes?.[at] && pieces(notes[at]);
      return note ? [[value, note]] : [];
    });
    const found = help && pieces(help);
    return found || choices.length ? [found ?? [], choices] : undefined;
  };
  const rows = names.toSorted().filter(name => !ownWords.has(name)).map(name => [name, settings[name] ? row(settings[name], pieces) : git[name] && row(git[name], named)])
    .filter(([, row]) => row).map(([name, row]) => JSON.stringify(name) + ':' + JSON.stringify(row));
  return '{"modules":[\n' + modules.map(module => JSON.stringify(module)).join(',\n') + '\n],\n"settings":{\n' + rows.join(',\n') + '\n}}\n';
}

/** One line for each text, so that changes are easy to read. */
export function written(words) {
  // The same text can have many names. This app has no chat.
  const other = ([module]) => /\/(?:chat|inlineChat|sessions|mcp)\/|[aA]gent/.test(module);
  words = new Map([...words].map(([text, names]) =>
    [text, [...names].sort((a, b) => other(a) - other(b)).slice(0, 4)]));
  const modules = [...new Set([...words.values()].flat().map(([module]) => module))].sort();
  const place = new Map(modules.map((module, ix) => [module, ix]));
  const names = [...words].map(([text, names]) =>
    JSON.stringify(text) + ':' + JSON.stringify(names.map(([module, key]) => [place.get(module), key])));
  return '{"modules":[\n' + modules.map(module => JSON.stringify(module)).join(',\n') +
    '\n],\n"words":{\n' + names.join(',\n') + '\n}}\n';
}

if (process.argv[1] === import.meta.filename) {
  // `npm run build` has unpacked the sources.
  const words = read(join(import.meta.dirname, source, 'src/vs'), join(import.meta.dirname, source, 'extensions'));
  writeFileSync(target, written(words.window));
  writeFileSync(hostTarget, written(words.host));
  const json = path => JSON.parse(readFileSync(path, 'utf8')), schemas = join(import.meta.dirname, 'dist/schemas');
  const git = join(import.meta.dirname, source, 'extensions/git');
  const names = Object.keys(json(join(app, 'workbench/settings/registered.json')));
  writeFileSync(settingsTarget, described(names, json(join(schemas, 'all-settings.json')), json(join(schemas, 'texts.json')),
    json(join(git, 'package.json')).contributes.configuration.properties, json(join(git, 'package.nls.json'))));
  console.log(words.window.size + ' texts of the window, ' + words.host.size + ' of the extension host');
}
