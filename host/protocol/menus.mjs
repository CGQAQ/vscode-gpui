// Compare the entries that Code OSS registers for its menus with those of this
// editor, for each system. The app has them in src/workbench/menus/table.txt.
// `-- --rows=EditorContext` writes the rows of a menu for that table.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { root, source as codeOss, version } from '../code-oss.mjs';
import { unpack } from '../unpack.mjs';
import { areaOf } from './declared.mjs';
import { outOfScope } from './key-reasons.mjs';
import { areas, leftOut } from './left-out.mjs';
import { menuReasons, noPlace, others } from './menu-reasons.mjs';
import { manifests, registered, systems } from './registered.mjs';
import { constants, same, terms, written } from './terms.mjs';

process.chdir(join(import.meta.dirname, '..'));
const option = name => process.argv.find(arg => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const theirs = option('registered') ? JSON.parse(readFileSync(option('registered'), 'utf8')) : await registered();
const names = Object.values(systems);

// Where extensions can add something. The fixture has an entry for each place.
const declared = readFileSync(join(codeOss, 'src/vs/workbench/services/actions/common/menusExtensionPoint.ts'), 'utf8');
const places = [...declared.matchAll(/^\t\tkey: '([^']+)',\n\t\tid: MenuId\.(?:for\(')?(\w+)/gm)].map(([, name, menu]) => ({ name, menu }));

/** The app has its own Git. These are the entries of VS Code's Git extension outside of editors. */
function ofGit() {
  const files = ['package.json', 'package.nls.json'].map(name => '/extensions/git/' + name);
  if (!files.every(file => existsSync(codeOss + file))) unpack(files.map(file => root + file));
  const { contributes, text } = manifests().find(({ name }) => name === 'git');
  const commands = new Map(contributes.commands.map(item => [item.command, item]));
  const submenus = new Map(contributes.submenus.map(item => [item.id, item]));
  return Object.entries(contributes.menus).flatMap(([name, items]) => {
    const menu = /^(scm|timeline)\//.test(name) ? places.find(place => place.name === name)?.menu : submenus.has(name) && name;
    if (!menu) return [];
    return items.map(({ command, submenu, group = '', when }) => {
      const at = group.lastIndexOf('@'), own = commands.get(command);
      return { menu, id: command, submenu, group: at > 0 ? group.slice(0, at) : group, order: at > 0 ? Number(group.slice(at + 1)) || 0 : 0,
        title: text(own ? own.title : submenus.get(submenu).label), when, enabled: own?.enablement, file: 'extensions/git/package.json' };
    });
  });
}
const git = ofGit();

const isLeftOut = ({ id = '', submenu = '', file }) => [file, /^extensions\.actions\.searchByCategory\./.test(id) ? '' : id, submenu].some(text => outOfScope.test(text))
  || leftOut.some(({ title }) => areas[areaOf(file.replace(/^vs\//, ''))] === title);
// These show the names with letters to press, which can be others.
const isBar = menu => /^Menubar|^(PanelPosition|PanelAlignment|ActivityBarPosition|ThemesSub|EditorRenderWhitespace|EditorActionsPosition|EditorTabsBarShow|OpenProfile$|Profiles$)/.test(menu);
const plain = title => (title ?? '').replaceAll('&&', '').replaceAll('...', '…').trim();

/** What an entry asks before it works, unless it asks the same before it shows. */
function needs(enabled, when, known) {
  const shown = terms(when, known);
  return terms(enabled, known).some(list => !list.length) || shown.every(list => terms(enabled, known).some(all => all.every(term => list.includes(term))))
    ? '' : enabled;
}
const both = (a, b) => a && b ? `(${a}) && (${b})` : a || b || '';
const read = item => ({
  menu: item.menu, runs: item.id ?? '>' + item.submenu, group: item.group ?? '', order: item.order ?? 0,
  title: plain(isBar(item.menu) ? item.bar : item.title), when: item.when ?? '', can: item.enabled ?? '', on: item.toggled ?? '', file: item.file,
});
const wanted = Object.fromEntries(names.map(system => [system, [...theirs[system].menus, ...git].filter(item => !isLeftOut(item)).map(read)]));

if (option('rows')) {
  const flags = { Windows: 'isWindows', Mac: 'isMac', Linux: 'isLinux' }, rows = new Map();
  for (const system of names) for (const { file, ...row } of wanted[system].filter(row => row.menu === option('rows'))) {
    const key = JSON.stringify(row);
    rows.set(key, [...rows.get(key) ?? [], flags[system]]);
  }
  console.log('## ' + option('rows'));
  for (const [key, on] of rows) {
    const row = JSON.parse(key), when = both(on.length < names.length && on.join(' || '), row.when), can = needs(row.can, when);
    const text = (name, condition) => condition ? ` | ${name}${written(terms(condition))}` : '';
    if (terms(when).length) console.log(`${row.group}@${row.order} | ${row.runs} | ${row.title}${when && terms(when)[0].length ? text('', when) : ''}${text('can ', can)}${text('on ', row.on)}`);
  }
  process.exit();
}

const table = [];
for (const line of readFileSync('../src/workbench/menus/table.txt', 'utf8').split('\n')) {
  if (line.startsWith('## ')) table.push({ name: line.slice(3).trim(), rows: [] });
  else if (line.trim() && !line.startsWith('#')) {
    const [place, runs, title, ...rest] = line.split(' | ').map(part => part.trim());
    const at = place.lastIndexOf('@'), row = { runs, title, group: place.slice(0, at), order: +place.slice(at + 1), when: '', can: '', on: '' };
    for (const part of rest) {
      const kind = /^(can|on) /.exec(part)?.[1] ?? 'when';
      row[kind] = kind === 'when' ? part : part.slice(kind.length + 1);
    }
    table.at(-1).rows.push({ ...row, menu: table.at(-1).name });
  }
}

/** Rows as one system has them, which can say the same in fewer words. */
function onSystem(rows, system) {
  const known = new Map([...constants, ...names.map(name => ['is' + name, name === system]), ['isMacNative', system === 'Mac']]);
  return rows.filter(row => terms(row.when, known).length).map(row => ({
    ...row, facts: {
      group: row.group, order: row.order, title: row.title, when: same(row.when, known),
      can: (can => can && same(can, known))(needs(row.can, row.when, known)), on: row.on && same(row.on, known),
    },
  }));
}

const used = new Set();
const fits = (name, row) => [row.runs, `${row.menu} ${row.runs}`].some(text => name.endsWith('*') ? text.startsWith(name.slice(0, -1)) : text === name);
const reason = row => menuReasons.find(({ names }) => {
  const found = names.find(name => fits(name, row));
  return found && used.add(found);
});
const found = { missing: new Map(), other: new Map(), extra: new Map() };
const note = (kind, menu, text, system) => {
  const rows = found[kind].get(menu) ?? found[kind].set(menu, new Map()).get(menu);
  rows.set(text, [...rows.get(text) ?? [], system === 'Mac' ? 'macOS' : system]);
};
const code = text => '`' + text + '`';
const counts = Object.fromEntries(names.map(system => [system, { total: 0, missing: 0, other: 0, extra: 0, purpose: 0 }]));
for (const system of names) for (const { name, rows } of table) {
  const mine = onSystem(rows, system), all = onSystem(wanted[system].filter(row => row.menu === name), system), count = counts[system];
  count.total += all.length;
  const take = test => { const at = mine.findIndex(test); return at < 0 ? undefined : mine.splice(at, 1)[0]; };
  const rest = all.filter(row => !take(own => own.runs === row.runs && JSON.stringify(own.facts) === JSON.stringify(row.facts)));
  for (const row of rest) {
    if (reason(row)) { count.purpose++; take(own => own.runs === row.runs); continue; }
    const own = take(own => own.runs === row.runs);
    const other = own && Object.keys(row.facts).filter(key => own.facts[key] !== row.facts[key]);
    count[own ? 'other' : 'missing']++;
    if (own) note('other', name, `${code(row.runs)}: ${other.map(key => `${key} is ${code(String(row.facts[key]) || 'nothing')}, here ${code(String(own.facts[key]) || 'nothing')}`).join('; ')}`, system);
    else note('missing', name, `${code(row.runs)}: ${row.title}`, system);
  }
  for (const row of mine) {
    if (reason(row)) { count.purpose++; continue; }
    count.extra++;
    note('extra', name, `${code(row.runs)}: ${row.title}`, system);
  }
}

const compared = new Set([...table.map(({ name }) => name), ...others.flatMap(({ names }) => names)]), rest = new Map();
for (const system of names) for (const { menu, runs } of wanted[system]) {
  if (!compared.has(menu)) rest.set(menu, (rest.get(menu) ?? new Set()).add(runs));
}

const { contributes } = JSON.parse(readFileSync('test/every-menu-fixture/package.json', 'utf8'));
const absent = noPlace.map(({ why, names }) => ({ why, names: places.map(({ name }) => name).filter(name => names.some(text => text.endsWith('*') ? name.startsWith(text.slice(0, -1)) : text === name)) }));
const unknown = places.map(({ name }) => name).filter(name => !contributes.menus[name] && !absent.some(({ names }) => names.includes(name)));

const lines = kind => [...found[kind]].flatMap(([menu, rows]) => [
  `<details><summary>${menu} · ${rows.size}</summary>`, '',
  ...[...rows].map(([text, on]) => `- ${text}${on.length < names.length ? ` (${on.join(', ')})` : ''}`).sort(), '', '</details>', '',
]);
const summary = [
  `| Code OSS ${version} | Entries | Missing | Different | Only here | On purpose |`, '| --- | ---: | ---: | ---: | ---: | ---: |',
  ...names.map(system => `| ${system === 'Mac' ? 'macOS' : system} | ${Object.values(counts[system]).join(' | ')} |`),
].join('\n');
const report = [
  '# Menus', '',
  'Generated by `npm run menus --prefix host` from the pinned Code OSS sources and from `src/workbench/menus/table.txt`. Built-in Chat,'
  + ' agents, telemetry and Microsoft account services are left out. Entries of the built-in extensions are not in it: the app reads the'
  + ' same manifests. Only Git is part of the app, so its entries in Source Control and Timeline are compared too.', '', summary, '',
  '## Missing', '', 'The menu does not have the entry here.', '', ...lines('missing'),
  '## Different', '', 'The entry has another group, order, title or condition here.', '', ...lines('other'),
  '## Only here', '', 'VS Code does not have the entry, or adds it in a way that the comparison does not see.', '', ...lines('extra'),
  '## On purpose', '', ...menuReasons.map(({ why, names }) => `- ${names.map(code).join(', ')}: ${why}`), '',
  '## Menus of extensions', '',
  `VS Code has ${places.length} places where extensions can add entries. ${places.length - unknown.length - absent.flatMap(({ names }) => names).length} of them work here,`
  + ' and `test/every-menu-fixture` has an entry for each.' + (unknown.length ? ` Not looked at: ${unknown.map(code).join(', ')}.` : ''), '',
  ...absent.map(({ why, names }) => `- ${names.map(code).join(', ')}: ${why}`), '',
  '## Menus that are not in the table', '',
  'The app builds these in its views, if it has them, and nothing compares their entries yet. The number is that of VS Code. Commands that the'
  + ' app does not have are in `parity.md`.', '',
  [...rest].sort(([a], [b]) => a < b ? -1 : 1).map(([menu, all]) => `${menu} ${all.size}`).join(', ') + '.', '',
  ...others.map(({ why, names }) => `- ${names.join(', ')}: ${why}`), '',
].join('\n');
const useless = menuReasons.flatMap(({ names }) => names).filter(name => !used.has(name));
if (useless.length) console.log('No longer needed in menu-reasons.mjs: ' + useless.join(', '));
if (process.argv.includes('--write')) writeFileSync('protocol/menus.md', report);
console.log(summary);
