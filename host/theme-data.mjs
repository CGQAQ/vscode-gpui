// Bundle the color themes of Code OSS and the usual value of every color, so
// a window has them before an extension host starts and without one. Run
// `npm run themes --prefix host` after changing the pinned release.
import { build } from 'esbuild';
import { createRequire } from 'node:module';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import typescript from 'typescript';
import oniguruma from 'vscode-oniguruma';
import textmate from 'vscode-textmate';
import { root, source } from './code-oss.mjs';
import { read as readArchive, unpack } from './unpack.mjs';

const cwd = import.meta.dirname;
const vs = resolve(cwd, source, 'src/vs');
export const files = {
  // Names and colors, for the window.
  themes: join(cwd, 'src/themes.json'),
  // Rules for scopes and semantic tokens, for the extension host.
  rules: join(cwd, 'src/theme-rules.json'),
  colors: join(cwd, 'src/theme-colors.json'),
  // What Code OSS makes of both, to check the window's own arithmetic.
  checks: join(cwd, '../src/theme/checks.json'),
};

// Colors of chat and agents, which this editor leaves out.
const unwanted = /^(?:chat|agents\w*|agentStatusIndicator|inlineChat\w*)\./;
const kinds = { vs: 'light', 'vs-dark': 'dark', 'hc-light': 'hcLight', 'hc-black': 'hcDark' };

function read(path) {
  // Themes allow comments and trailing commas.
  const { config, error } = typescript.parseConfigFileTextToJson(path, readFileSync(path, 'utf8'));
  if (error) throw new Error(`Could not read ${path}`);
  return config;
}

// The included file comes first, and what follows wins.
function flatten(path, theme = { colors: {}, rules: [], semantic: {} }) {
  const data = read(path);
  if (data.include) flatten(resolve(path, '..', data.include), theme);
  for (const [key, value] of Object.entries(data.colors ?? {})) {
    if (unwanted.test(key)) continue;
    // "default" asks for the usual value instead of the included one.
    if (value === 'default') delete theme.colors[key];
    else if (typeof value === 'string') theme.colors[key] = value.toLowerCase();
  }
  for (const { scope, settings: { foreground, fontStyle } = {} } of data.tokenColors ?? []) {
    if (scope) theme.rules.push({ scope, settings: { foreground, fontStyle } });
  }
  Object.assign(theme.semantic, data.semanticTokenColors);
  theme.highlighting ||= data.semanticHighlighting;
  return theme;
}

// What the native grammars call something, and its usual scope.
const roles = {
  attribute: 'entity.other.attribute-name', block: 'meta.block', boolean: 'constant.language',
  comment: 'comment.line', constant: 'variable.other.constant', 'css.property': 'support.type.property-name.css',
  'css.selector': 'entity.other.attribute-name.class.css', 'css.value': 'support.constant.property-value.css',
  emphasis: 'markup.italic', 'emphasis.strong': 'markup.bold', function: 'entity.name.function',
  'function.builtin': 'support.function', 'json.property': 'support.type.property-name.json', keyword: 'keyword',
  'keyword.control': 'keyword.control', 'keyword.operator': 'keyword.operator.expression',
  link: 'markup.underline.link', 'quote.mark': 'punctuation.definition.quote.begin.markdown',
  list: 'punctuation.definition.list.begin.markdown', number: 'constant.numeric', operator: 'keyword.operator',
  property: 'variable.other.property', 'property.key': 'meta.object-literal.key', quote: 'markup.quote',
  raw: 'markup.inline.raw', storage: 'storage.type', 'storage.modifier': 'storage.modifier',
  string: 'string.quoted.double', 'string.attribute': 'string.quoted.double.html',
  'string.escape': 'constant.character.escape', 'string.regex': 'string.regexp', tag: 'entity.name.tag',
  'tag.punctuation': 'punctuation.definition.tag', template: 'punctuation.definition.template-expression.begin',
  'text.embedded': 'meta.embedded', title: 'markup.heading', type: 'entity.name.type', 'type.builtin': 'support.type',
  variable: 'variable.other.readwrite', 'variable.language': 'variable.language.this',
  'variable.parameter': 'variable.parameter',
};

// Let TextMate choose the rule for each of these, so that the order and the
// parents of selectors count.
async function tokens(rules) {
  await (loading ??= oniguruma.loadWASM(readFileSync(createRequire(import.meta.url).resolve('vscode-oniguruma/release/onig.wasm'))));
  const names = Object.keys(roles), unset = '#010203';
  const registry = new textmate.Registry({
    onigLib: Promise.resolve({
      createOnigScanner: patterns => new oniguruma.OnigScanner(patterns),
      createOnigString: text => new oniguruma.OnigString(text),
    }),
    loadGrammar: async () => ({
      scopeName: 'source.roles', repository: {},
      patterns: names.map((name, i) => ({ match: String.fromCharCode(97 + i / 26) + String.fromCharCode(97 + i % 26), name: roles[name] })),
    }),
  });
  registry.setTheme({ settings: [{ settings: { foreground: unset } }, ...rules] });
  const grammar = await registry.loadGrammar('source.roles'), colors = registry.getColorMap();
  return Object.fromEntries(names.map((name, i) => {
    const text = String.fromCharCode(97 + i / 26) + String.fromCharCode(97 + i % 26);
    const flags = grammar.tokenizeLine2(text, textmate.INITIAL).tokens[1];
    // See `EncodedTokenAttributes` of TextMate.
    const color = colors[flags >>> 15 & 0x1ff]?.toLowerCase(), font = flags >>> 11 & 15;
    const words = [color === unset ? '' : color, font & 1 && 'italic', font & 2 && 'bold'];
    return [name, words.filter(word => word).join(' ')];
  }));
}
let loading;

export async function themes() {
  const cache = mkdtempSync(join(cwd, '.cache/themes-'));
  try {
    unpack(/^[^/]+\/extensions\/theme-[^/]+\/(?:package(?:\.nls)?|themes\/[^/]+)\.json$/, cache);
    const extensions = join(cache, root, 'extensions'), list = [], rules = {};
    for (const name of readdirSync(extensions).sort()) {
      const { publisher, name: id, contributes } = read(join(extensions, name, 'package.json'));
      const texts = read(join(extensions, name, 'package.nls.json'));
      for (const theme of contributes.themes ?? []) {
        const { colors, rules: scopes, semantic, highlighting = false } = flatten(join(extensions, name, theme.path));
        list.push({
          id: theme.id, label: texts[theme.label.slice(1, -1)], kind: kinds[theme.uiTheme],
          source: publisher + '.' + id, colors, tokens: await tokens(scopes),
        });
        rules[theme.id] = { kind: kinds[theme.uiTheme], highlighting, semantic, rules: scopes };
      }
    }
    return { list, rules };
  } finally { rmSync(cache, { recursive: true, force: true }); }
}

const skipped = /[\\/](?:sessions|chat|inlineChat|agentsVoice|test|interactive)[\\/]|agentsColors|colorUtils|colorExtensionPoint/;

function registering(dir, found = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (skipped.test(path)) continue;
    if (entry.isDirectory()) registering(path, found);
    else if (entry.name.endsWith('.ts') && readFileSync(path, 'utf8').includes('registerColor(')) found.push(path);
  }
  return found;
}

// The window paints changed files with these, whoever finds the changes.
function gitColors() {
  const text = readArchive(root + '/extensions/git/package.json');
  return JSON.parse(text).contributes.colors;
}

// Run the files that register colors as they are. Whatever else they import
// becomes an empty stand-in, because only the registry is wanted.
export async function colors(list) {
  const paths = registering(vs).sort().map(path => path.replaceAll('\\', '/'));
  const registry = JSON.stringify(vs.replaceAll('\\', '/') + '/platform/theme/common/colorUtils.ts');
  const color = JSON.stringify(vs.replaceAll('\\', '/') + '/base/common/color.ts');
  // Two files wait until their part of the workbench asks for the colors.
  const later = paths.filter(path => /export function registerColors\(\)/.test(readFileSync(path, 'utf8')));
  if (later.length !== 2) throw new Error('Review how Code OSS registers its colors');
  const { outputFiles: [bundle] } = await build({
    stdin: {
      contents: paths.map(path => `import ${JSON.stringify(path)};`).join('\n') + '\n' +
        later.map((path, i) => `import { registerColors as later${i} } from ${JSON.stringify(path)};\nlater${i}();`).join('\n') +
        `\nexport { getColorRegistry } from ${registry};\nexport { Color } from ${color};`,
      resolveDir: cwd,
    },
    bundle: true, write: false, format: 'esm', platform: 'node', target: 'node24', logLevel: 'error',
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } },
    plugins: [{
      name: 'only-colors',
      setup(context) {
        const wanted = new Set(paths.map(path => resolve(path)));
        context.onResolve({ filter: /.*/ }, ({ path, importer, kind }) => {
          if (kind === 'entry-point' || !importer || importer === '<stdin>') return;
          if (path.endsWith('.css')) return { path, namespace: 'nothing' };
          const file = resolve(importer, '..', path).replace(/\.js$/, '.ts');
          const real = wanted.has(file) || /[\\/]vs[\\/](?:base[\\/]common|platform[\\/](?:theme|registry|jsonschemas|instantiation)[\\/]common|nls)/.test(file);
          return real && existsSync(file) ? { path: file } : { path, namespace: 'nothing' };
        });
        context.onLoad({ filter: /.*/, namespace: 'nothing' }, () => ({
          // Bundled code reads the names of an import through the prototype.
          contents: `const get = (target, key) => key === Symbol.toPrimitive ? () => 0 : key === Symbol.iterator ? function* () {} :
              key === 'prototype' ? target.prototype : key === '__esModule' ? true : any;
            const names = new Proxy({}, { get });
            const any = new Proxy(function () {}, { get, getPrototypeOf: () => names, apply: () => any, construct: () => any });
            module.exports = any;`,
          loader: 'js',
        }));
      },
    }],
  });
  const cache = join(cwd, '.cache/theme-colors.mjs');
  writeFileSync(cache, bundle.contents);
  const timers = globalThis.setTimeout;
  try {
    // The registry reports its changes later, and nobody listens here.
    globalThis.setTimeout = () => 0;
    const { getColorRegistry, Color } = await import(`file://${cache}?${Date.now()}`);
    // Short names of the transforms, in the order of `ColorTransformType`.
    const value = item => {
      if (item == null) return null;
      if (item instanceof Color) {
        const hex = Color.Format.CSS.formatHexA(item, true).toLowerCase();
        // Two digits don't always hold the exact opacity.
        const { r, g, b, a } = item.rgba;
        return Color.fromHex(hex).rgba.a === a ? hex : ['opacity', value(Color.fromHex('#' + [r, g, b].map(n => n.toString(16).padStart(2, '0')).join(''))), a];
      }
      if (typeof item === 'string') return item.startsWith('#') ? value(Color.fromHex(item)) : item;
      switch (item.op) {
        case 0: return ['darken', value(item.value), item.factor];
        case 1: return ['lighten', value(item.value), item.factor];
        case 2: return ['transparent', value(item.value), item.factor];
        case 3: return ['opaque', value(item.value), value(item.background)];
        case 4: return ['first', ...item.values.map(value)];
        case 5: return ['subtle', value(item.value), value(item.background), item.factor, item.transparency];
        case 6: return ['if', item.if, value(item.then), value(item.else)];
        case 7: return ['mix', value(item.color), value(item.with), item.ratio ?? 0.5];
        case 8: return ['opacity', value(item.value), item.opacity];
        case 9: return ['theme', item.color];
      }
      throw new Error('Review the color transforms of Code OSS');
    };
    const result = {}, registry = getColorRegistry();
    for (const { id, defaults } of registry.getColors()) {
      const each = defaults && typeof defaults === 'object' && 'light' in defaults && 'dark' in defaults
        ? ['dark', 'light', 'hcDark', 'hcLight'].map(kind => value(defaults[kind])) : [value(defaults)];
      const [first] = each.map(item => JSON.stringify(item));
      result[id] = each.every(item => JSON.stringify(item) === first) ? [each[0]] : each;
    }
    // Extensions call the kinds differently, and leave high contrast to the usual ones.
    for (const { id, defaults } of gitColors()) {
      const { dark, light, highContrast = dark, highContrastLight = light } = defaults;
      result[id] = [dark, light, highContrast, highContrastLight].map(value);
      registry.registerColor(id, { dark, light, hcDark: highContrast, hcLight: highContrastLight }, '');
    }
    const sorted = Object.fromEntries(Object.entries(result).sort(([a], [b]) => a < b ? -1 : 1));
    const checks = Object.fromEntries(list.map(({ id, kind, colors }) => {
      const theme = {
        type: kind, defines: key => key in colors,
        getColor: key => key in colors ? Color.fromHex(colors[key]) : registry.resolveDefaultColor(key, theme),
      };
      return [id, checksum(Object.keys(sorted).map(key => {
        const color = theme.getColor(key);
        return key + '=' + (color ? Color.Format.CSS.formatHexA(color).toLowerCase() : '') + '\n';
      }).join(''))];
    }));
    return { colors: sorted, checks };
  } finally {
    globalThis.setTimeout = timers;
    rmSync(cache, { force: true });
  }
}

// FNV-1a, which is a few lines in Rust as well.
function checksum(text) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of Buffer.from(text)) hash = (hash ^ BigInt(byte)) * 0x100000001b3n & 0xffffffffffffffffn;
  return hash.toString(16).padStart(16, '0');
}

const rows = items => '[\n' + items.map(item => JSON.stringify(item)).join(',\n') + '\n]\n';
const map = value => '{\n' + Object.entries(value).map(([key, item]) => JSON.stringify(key) + ':' + JSON.stringify(item)).join(',\n') + '\n}\n';
export async function text() {
  const { list, rules } = await themes();
  const usual = await colors(list);
  return { themes: rows(list), rules: map(rules), colors: map(usual.colors), checks: map(usual.checks) };
}

if (process.argv[1] === import.meta.filename) {
  for (const [name, content] of Object.entries(await text())) writeFileSync(files[name], content);
}
