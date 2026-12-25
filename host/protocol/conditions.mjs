// Compare the names that `when` can ask in Code OSS with those that this app
// knows: in its window, or in the extension host for the menus that it builds.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { source, version } from '../code-oss.mjs';
import { conditionReasons } from './condition-reasons.mjs';
import { areaOf } from './declared.mjs';
import { outOfScope } from './key-reasons.mjs';
import { areas, leftOut } from './left-out.mjs';
import { manifests, registered, systems } from './registered.mjs';

process.chdir(join(import.meta.dirname, '..'));
const option = name => process.argv.find(arg => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const theirs = option('registered') ? JSON.parse(readFileSync(option('registered'), 'utf8')) : await registered();

function files(folder, end) {
  return readdirSync(folder, { withFileTypes: true }).flatMap(entry => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return /^(test|node_modules|smoke)$/.test(entry.name) ? [] : files(path, end);
    return path.endsWith(end) && entry.name !== 'smoke.rs' ? [path] : [];
  });
}

// The names of VS Code. Some are only made where they get their value.
const names = new Map();
for (const system of Object.values(systems)) for (const { key, about, file } of theirs[system].names) names.set(key.trim(), { about, file });
const src = join(source, 'src');
for (const path of files(join(src, 'vs/workbench'), '.ts').concat(files(join(src, 'vs/platform'), '.ts'), files(join(src, 'vs/editor'), '.ts'))) {
  for (const [, key] of readFileSync(path, 'utf8').matchAll(/createKey(?:<[^>()]*>)?\(\s*['"]([^'"]+)['"]/g)) {
    if (!names.has(key)) names.set(key, { file: relative(src, path).replaceAll('\\', '/') });
  }
}

// What the app tells: the names in the functions that answer conditions.
const known = new Set();
for (const path of files('../src', '.rs')) {
  const text = readFileSync(path, 'utf8').replaceAll('\r\n', '\n').split('#[cfg(test)]\nmod tests {')[0];
  const [, list] = /const NAMES: &str = "([^"]*)"/.exec(text) ?? [];
  for (const name of (list ?? '').split(/[\s\\]+/)) known.add(name);
  const answers = /^( *)(?:pub(?:\([^)]*\))? )?(?:fn (?:\w*_)?(?:context|facts|keys|get|kind_of)\b[^]*?\n\1\}|const [A-Z]+: \[[^=]*= \[[^]*?\];)/gm;
  for (const [body] of text.matchAll(answers)) for (const [, name] of body.matchAll(/"([\w.:-]+)"/g)) known.add(name);
}
// The extension host decides these for shortcuts, too.
const [, decided] = /const mine = new Set\(\[([^\]]*)\]/.exec(readFileSync('src/menus.mjs', 'utf8'));
for (const [, name] of decided.matchAll(/'(\w+)'/g)) known.add(name);
const host = new Set();
// These have no value in a window. The workflow of the table lists them.
const [, listed] = /const OF_PLACES: &str = "([^"]*)"/.exec(readFileSync('../src/workbench/smoke/menu_table.rs', 'utf8'));
const ofRows = new Set(listed.split(/[\s\\]+/));
// The menus that the app builds itself fill in what is true of their row.
for (const path of files('../src/workbench/menus', '.rs')) {
  for (const [, name] of readFileSync(path, 'utf8').matchAll(/\(\s*"([\w.:-]+)",\s*(?:flag|match|"|cut)/g)) host.add(name);
}
for (const path of files('src', '.mjs')) {
  const text = readFileSync(path, 'utf8');
  for (const [, name] of text.matchAll(/['"`]([\w.:-]+)['"`]/g)) host.add(name);
  for (const [, name] of text.matchAll(/[{,]\s*(\w+)(?=[:,}])/g)) host.add(name);
}

// Who asks: shortcuts, menus, and the built-in extensions.
const asked = new Map();
const ask = (when, who) => {
  const text = String(when ?? '').replace(/'[^']*'/g, ' ').replace(/=~ ?\/(?:[^/\\]|\\.)*\/\w*/g, ' ');
  for (const [name] of text.matchAll(/[\w.:-]+/g)) asked.set(name, (asked.get(name) ?? new Set()).add(who));
};
const isLeftOut = (file, ...ids) => [file, ...ids].some(text => outOfScope.test(text ?? ''))
  || leftOut.some(({ title }) => areas[areaOf(file.replace(/^vs\//, ''))] === title);
for (const system of Object.values(systems)) {
  for (const { id, when, file } of theirs[system].keys) if (!isLeftOut(file ?? '', id)) ask(when, 'shortcuts');
  for (const { id, submenu, when, enabled, toggled, file } of theirs[system].menus) {
    if (!isLeftOut(file ?? '', id, submenu)) for (const condition of [when, enabled, toggled]) ask(condition, 'menus');
  }
}
for (const { name, contributes } of manifests()) {
  const visit = value => {
    for (const [key, inner] of Object.entries(value)) {
      if (/^(when|enablement)$/.test(key) && typeof inner === 'string') ask(inner, name);
      else if (inner && typeof inner === 'object') visit(inner);
    }
  };
  visit(contributes);
}

const used = new Set();
const fits = (wanted, name) => wanted.endsWith('*') ? name.startsWith(wanted.slice(0, -1)) : wanted === name;
const reason = name => conditionReasons.find(({ names }) => {
  const found = names.find(wanted => fits(wanted, name));
  return found && used.add(found);
});
const count = { total: 0, window: 0, host: 0, missing: 0, purpose: 0 }, missing = new Map(), onlyHost = [];
for (const [name, { about, file }] of [...names].sort(([a], [b]) => a < b ? -1 : 1)) {
  if (isLeftOut(file ?? '', name)) continue;
  count.total++;
  if (ofRows.has(name)) { count.host++; onlyHost.push(name); continue; }
  if (known.has(name)) { count.window++; continue; }
  if (reason(name)) { count.purpose++; continue; }
  if (host.has(name)) { count.host++; onlyHost.push(name); continue; }
  count.missing++;
  const area = areaOf(file.replace(/^vs\//, ''));
  missing.set(area, [...missing.get(area) ?? [], `- \`${name}\`${about ? ': ' + about : ''}${asked.has(name) ? ` Asked by ${[...asked.get(name)].join(', ')}.` : ''}`]);
}

const summary = [
  `| Code OSS ${version} | Known in the window | Only in menus of rows | Missing | Left out |`, '| ---: | ---: | ---: | ---: | ---: |',
  `| ${Object.values(count).join(' | ')} |`,
].join('\n');
const report = [
  '# Names in conditions', '',
  'Generated by `npm run conditions --prefix host` from the pinned Code OSS sources and from those of the app. A `when` asks for these names. Built-in Chat,'
  + ' agents, telemetry and Microsoft account services are left out. **Developer: Inspect Context Keys** shows the values.', '', summary, '',
  '## Missing', '', 'The app does not know the name. A condition that asks for it never holds, or always with `!`.', '',
  ...[...missing].flatMap(([area, rows]) => [`<details><summary>${area} · ${rows.length}</summary>`, '', ...rows, '', '</details>', '']),
  '## Only in menus of rows', '', 'The app and the extension host fill these in for the row or the page that a menu is for. `keybindings.json` can\'t use them.', '',
  onlyHost.map(name => `\`${name}\``).join(', ') + '.', '',
  '## Left out', '', ...conditionReasons.map(({ why, names }) => `- ${names.map(name => `\`${name}\``).join(', ')}: ${why}`), '',
].join('\n');
const useless = conditionReasons.flatMap(({ names }) => names).filter(name => !used.has(name));
if (useless.length) console.log('No longer needed in condition-reasons.mjs: ' + useless.join(', '));
if (process.argv.includes('--write')) writeFileSync('protocol/conditions.md', report);
console.log(summary);
