// The commands and settings that the pinned Code OSS sources declare. A name
// that looks like a command can also be the ID of a button in a message, of an
// editor or of a view. Those are told apart here.
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

const skipped = /^(test|node_modules|dist|\.cache)$/;
const areas = {
  parts: 'workbench', codeEditor: 'editor', browser: 'workbench', actions: 'workbench', config: 'editor', common: 'editor options',
  'electron-browser': 'windows',
};

export function* files(dir, ext) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!skipped.test(entry.name)) yield* files(path, ext);
    } else if (ext.test(entry.name)) yield path;
  }
}

/** The text up to the bracket that closes the one before `start`. */
function body(text, start) {
  let depth = 1, i = start;
  for (let quote; i < text.length && depth; i++) {
    const c = text[i];
    if (quote) {
      if (c === '\\') i++;
      else if (c === quote || c === '\n' && quote !== '`') quote = undefined;
    } else if (c === '/' && text[i + 1] === '/') i = text.indexOf('\n', i) >>> 0;
    else if (c === '/' && text[i + 1] === '*') i = text.indexOf('*/', i) >>> 0;
    else if (c === "'" || c === '"' || c === '`') quote = c;
    else if (c === '{') depth++;
    else if (c === '}') depth--;
  }
  return text.slice(start, i - 1);
}

const name = `(?:['"\`]([\\w./-]+)['"\`]|([A-Za-z_]\\w*(?:\\.\\w+)*))`;

/** What constants, members of classes and enums, and parts of objects are. */
function constants(sources) {
  const all = new Map();
  const put = (key, value, path) => { if (!all.has(key)) all.set(key, []); all.get(key).push([value, path]); };
  for (const [path, text] of sources) {
    for (const [, key, value] of text.matchAll(/(?:const|let)\s+(\w+)(?::\s*\w+)?\s*=\s*['"`]([\w./-]+)['"`]/g)) put(key, value, path);
    for (const match of text.matchAll(/(?:class|(?:const\s+)?enum|const|namespace)\s+(\w+)[^{;=]*(?:=\s*(?:Object\.freeze\()?)?\{/g)) {
      const inner = body(text, match.index + match[0].length);
      for (const [, key, value] of inner.matchAll(/(?:^|[\s,])(\w+)(?::\s*\w+)?\s*[=:]\s*['"`]([\w./-]+)['"`]/g)) put(match[1] + '.' + key, value, path);
    }
  }
  return (key, path) => {
    const found = all.get(key);
    return (found?.find(entry => entry[1] === path) ?? found?.[0])?.[0];
  };
}

/** Whether a class is a command, or a button, which extends `Action`. */
function classes(sources) {
  const bases = new Map();
  for (const [path, text] of sources) {
    for (const [, own, base] of text.matchAll(/class\s+(\w+)(?:<[^{]*?>)?\s+extends\s+(\w+)/g)) {
      if (!bases.has(own)) bases.set(own, []);
      bases.get(own).push([base, path]);
    }
  }
  const registered = /^(Action2|EditorAction|EditorAction2|MultiEditorAction|EditorCommand|Command|MultiCommand|ProxyCommand)$/;
  return (base, path) => {
    for (let steps = 0; base && steps < 12; steps++) {
      if (registered.test(base)) return true;
      if (base === 'Action') return false;
      const found = bases.get(base);
      base = (found?.find(entry => entry[1] === path) ?? found?.[0])?.[0];
    }
  };
}

/** Classes that put the first thing they are made with into the name of their
 * command. */
function patterns(sources) {
  const all = new Map(), exported = new Map();
  for (const [path, text] of sources) {
    const start = /class\s+(\w+)[^{]*\{\s*constructor\(\s*(?:(?:private|protected|public|readonly)\s+)*(\w+)[^{]*\{\s*super\(\{\s*id:\s*`([\w.]*)\$\{(\w+)\}([\w.]*)`/g;
    for (const [, own, first, before, used, after] of text.matchAll(start)) {
      if (first !== used) continue;
      all.set(path + ' ' + own, [before, after]);
      if (text.includes('export class ' + own + ' ')) exported.set(own, [before, after]);
    }
  }
  return (base, path) => all.get(path + ' ' + base) ?? exported.get(base);
}

/** Names that one constant has, which nothing reads. */
function leftovers(sources, ids) {
  const quoted = new Map(), names = new Map(), counts = new Map();
  for (const [, text] of sources) {
    for (const [, id] of text.matchAll(/['"`]([\w.-]+)['"`]/g)) if (ids.has(id)) quoted.set(id, (quoted.get(id) ?? 0) + 1);
    for (const match of text.matchAll(/(\w+)(?::\s*\w+)?\s*=\s*['"`]([\w.-]+)['"`]/g)) {
      if (!ids.has(match[2])) continue;
      const before = text.slice(0, match.index), open = before.slice(before.lastIndexOf('\n}') + 1);
      const [, kind, own] = open.slice(Math.max(open.lastIndexOf('class '), open.lastIndexOf('enum '), 0)).match(/^(class|enum) (\w+)/) ?? [];
      names.set(match[2], kind === 'enum' ? own + '.' + match[1] : kind && /^id$/i.test(match[1]) ? own : match[1]);
    }
  }
  for (const name of names.values()) counts.set(name, 0);
  for (const [, text] of sources) {
    for (const [word, member] of text.matchAll(/\b\w+(?=(\.\w+)?)/g)) {
      for (const name of [word, word + member]) if (counts.has(name)) counts.set(name, counts.get(name) + 1);
    }
  }
  const unread = ([id, name]) => quoted.get(id) === 1 && counts.get(name) === (name.includes('.') ? 0 : 1);
  return new Set([...names].filter(unread).map(([id]) => id));
}

// Names of commands that are written out, wherever they are.
const prefix = ['workbench\\.(?:action|files\\.action|view|panel|debug|extensions|scm|profiles|trust|explorer|editor)',
  'editor\\.(?:action|fold|unfold|toggle|debug)', 'search\\.action', 'cursor', 'delete',
  ...['debug', 'testing', 'notebook', 'list', 'timeline', 'merge', 'mergeEditor', 'scm', 'files?', 'interactive',
    'repl', 'breadcrumbs', 'outline', 'markers', 'problems', 'markdown'].map(name => name + '\\.')].join('|');
const written = `(?:\\bid:\\s*|ID\\s*=\\s*|Id\\s*=\\s*|registerCommand\\(\\s*|COMMAND\\w*\\s*=\\s*|super\\(\\s*)`
  + `['"\`]((?:${prefix})[A-Za-z0-9_.-]+)['"\`]|(?<=\\n)\\s+[A-Z]\\w+\\s*=\\s*'(workbench\\.action\\.[A-Za-z0-9_.-]+)'`;
const owner = '(?:editor|workbench|files|search|terminal|debug|scm|git|explorer|window|zenMode|problems|breadcrumbs|outline'
  + '|timeline|notebook|testing|diffEditor|mergeEditor|output|comments|markdown|extensions|task|update|security'
  + '|accessibility|multiDiffEditor|emmet|interactiveWindow|http|keyboard|launch|application|imageCarousel|issueReporter'
  + '|mediaPreview|network|onboarding|remote|screencastMode)';
// What a schema of a setting starts with.
const schema = `(?=\\s*(?:\\/\\/[^\\n]*\\n\\s*)*(?:'?(?:type|description|markdownDescription|enum|default|scope|\\$ref|oneOf|anyOf|title`
  + `|restricted|tags|deprecationMessage|markdownDeprecationMessage|order|allOf|included|policy|experiment)'?:|\\.\\.\\.))`;

/** The part of VS Code that a file below `src/vs` belongs to. */
export function areaOf(path) {
  const part = path.match(/(?:contrib|parts|services)\/([^/]+)/)?.[1] ?? path.split('/')[1];
  return areas[part] ?? (part ?? 'base').replace(/Contrib$|\.ts$/, '');
}

export function declared(upstream, scope) {
  const sources = [...files(upstream, /\.ts$/)]
    .map(path => [relative(upstream, path).replaceAll('\\', '/'), readFileSync(path, 'utf8')]);
  const value = constants(sources), command = classes(sources), pattern = patterns(sources);
  const commands = new Map(), settings = new Map(), looks = new Map(), buttons = new Map(), views = new Map();
  for (const [path, text] of sources) {
    if (scope.test(path)) continue;
    const area = areaOf(path);
    const add = (map, literal, key, end = '') => {
      const id = literal ?? value(key, path);
      if (!id || scope.test(id) || /^[_.]|[./_]$|^[a-z]+$|\//.test(id) && !/^(undo|redo|tab|outdent)$/.test(id)) return;
      if (!map.has(id + end)) map.set(id + end, area);
    };
    const each = (map, expression) => {
      for (const [, literal, key] of text.matchAll(new RegExp(expression, 'g'))) add(map, literal, key);
    };
    // Functions that take the ID first, or an object with it.
    each(commands, `\\bregister\\w*(?:Command|Action|KeybindingRule|Alias)\\w*\\(\\s*(?:\\{\\s*(?:[a-z]\\w*: [^,\\n]+,\\s*)?id:\\s*)?${name}\\s*[,}]`);
    // Classes, and objects made of a class of commands. Some have options
    // before the object with the ID.
    for (const match of text.matchAll(new RegExp(`super\\(\\s*(?:\\{[^{}]*\\},\\s*(?=\\{))?(?:\\{\\s*(?:\\.\\.\\.\\w+,\\s*)?id:\\s*)?${name}\\s*[,)}]`, 'g'))) {
      const before = text.slice(0, match.index);
      const base = before.slice(before.lastIndexOf('class ')).match(/^class\b[^{]*?\bextends\s+(\w+)/)?.[1];
      const kind = base && command(base, path);
      const around = base && pattern(base, path);
      if (around) add(commands, around.join(match[1] ?? value(match[2], path) ?? ''));
      else if (kind !== undefined) add(kind ? commands : buttons, match[1], match[2]);
    }
    for (const match of text.matchAll(new RegExp(`new\\s+(\\w+)(?:<[^(]*>)?\\(\\{\\s*id:\\s*${name}\\s*,`, 'g'))) {
      if (command(match[1], path)) add(commands, match[2], match[3]);
    }
    each(buttons, `\\b(?:toAction\\(\\{\\s*id:|new Action\\()\\s*${name}\\s*,`);
    // The ID of a class of buttons, which its constructor may take from outside.
    for (const [, base, inside] of text.matchAll(/class\s+\w+(?:<[^{]*?>)?\s+extends\s+(\w+)[^{]*\{([^{]*)/g)) {
      const own = inside.match(new RegExp(`static readonly ID(?::\\s*string)?\\s*=\\s*${name};`));
      if (own && command(base, path) === false) add(buttons, own[1], own[2]);
    }
    // A view has a command that shows it, and so has a group of views.
    each(commands, `openCommandActionDescriptor:\\s*\\{\\s*id:\\s*${name}`);
    for (const { 1: literal, 2: key, 3: type } of text.matchAll(
      new RegExp(`\\bid:\\s*${name},(?:[^{}]|\\{[^{}]*\\}){0,900}?ctorDescriptor:\\s*new SyncDescriptor\\((\\w+)`, 'g'))) {
      add(views, literal, key);
      if (!type.endsWith('Container')) add(commands, literal, key, '.focus');
    }
    for (const [, one, other] of text.matchAll(new RegExp(written, 'g'))) add(looks, one ?? other);
    if (/registerConfiguration\(|IConfigurationNode|IConfigurationPropertySchema|configurationRegistry/i.test(text)) {
      each(settings, `(?<=\\n)\\s*\\[?${name}\\]?\\s*:\\s*\\{${schema}`);
    }
    if (/configuration|contribution|common\/config|terminal\.ts$|notebookCommon/i.test(path)) {
      each(settings, `(?<=\\n)\\s*'(${owner}\\.[A-Za-z0-9.-]+)'\\s*:\\s*\\{`);
      each(settings, `(?<=\\n)\\s*(?!key:)\\w+\\s*[=:]\\s*'(terminal\\.integrated\\.[A-Za-z0-9.-]+|(?:notebook|interactiveWindow)\\.[A-Za-z0-9.-]+)',?;?\\r?\\n`);
    }
    if (path.endsWith('common/config/editorOptions.ts')) options(text, id => add(settings, id));
  }
  for (const id of settings.keys()) if (!new RegExp(`^${owner}\\.`).test(id)) settings.delete(id);
  const others = new Map(), unread = leftovers(sources, new Set([...looks.keys(), ...commands.keys()]));
  for (const id of commands.keys()) if (unread.has(id)) commands.delete(id);
  for (const [id, area] of looks) {
    if (commands.has(id)) continue;
    const editor = /^workbench\.editor(s?\.|inputs\.|NotRestorable$|Parts$)|\.[iI]nput2?$/.test(id);
    const kind = unread.has(id) ? 'unread' : buttons.has(id) ? 'button' : views.has(id) ? 'view' : editor && 'editor';
    if (kind) others.set(id, { kind, area });
    else commands.set(id, area);
  }
  for (const id of views.keys()) settings.delete(id);
  // The title bar hides its parts with commands of their own.
  for (const id of commands.keys()) if (settings.has(id)) commands.delete(id);
  return { commands, settings, others };
}

/** Options of the text editor. One without a description is no setting: pages
 * that embed the editor use it. A group has settings with names of their own. */
function options(text, add) {
  const start = /(new Editor\w*(?:Option|Enum\w*)(?:<[^(]*>)?|super)\(\s*EditorOption\.\w+,\s*'(\w+)'/g;
  for (const { 1: kind, 2: id, index } of text.matchAll(start)) {
    const end = kind === 'super' ? /\);\r?\n/ : /\)\),?\r?\n/;
    const option = text.slice(index).split(end, 1)[0];
    if (/description:/i.test(option) && !/^\s*(?:'editor\.|\[\w+\.\w+\]:)/m.test(option)) add('editor.' + id);
  }
}
