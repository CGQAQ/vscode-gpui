// Compare the default keys that Code OSS registers with those of this editor,
// for each system. VS Code's sources are loaded for theirs, and the app is
// asked for its own. The place that has the keyboard stands for the condition
// of a key; what a condition asks beyond that is not compared.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { version } from '../code-oss.mjs';
import { areas, leftOut } from './left-out.mjs';
import { areaOf } from './declared.mjs';
import { keyReasons, outOfScope } from './key-reasons.mjs';
import { fact, places, textOnly } from './places.mjs';
import { registered, systems } from './registered.mjs';
import { holds, reaches } from './when.mjs';

process.chdir(join(import.meta.dirname, '..'));

/** The keys of the app on each system, and its names of commands. The first time this builds its tests. */
function app(asked) {
  const folder = mkdtempSync(join(tmpdir(), 'code-gpui-keys-')), path = join(folder, 'keys.json');
  try {
    writeFileSync(path, JSON.stringify(asked));
    const { status, error } = spawnSync('cargo', ['test', '--locked', '--quiet', 'keys_for_the_comparison_with_code_oss'],
      { cwd: '..', env: { ...process.env, CODE_GPUI_KEYS: path }, stdio: ['ignore', 'ignore', 'inherit'] });
    if (status !== 0) throw error ?? new Error('The app did not answer');
    return JSON.parse(readFileSync(path, 'utf8'));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

const written = key => key.toLowerCase().split(' ').map(chord => {
  const parts = chord.split(/\+(?=.)/), last = parts.pop();
  return [...parts.map(part => part === 'win' ? 'meta' : part).sort(), last].join('+');
}).join(' ');

// Both sides can also come from files, which saves time while this changes.
const option = name => process.argv.find(arg => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const theirs = option('registered') ? JSON.parse(readFileSync(option('registered'), 'utf8')) : await registered();
const asked = [...new Set(Object.values(systems).flatMap(system => theirs[system].keys.map(({ id }) => id)))];
const ours = option('app') ? JSON.parse(readFileSync(option('app'), 'utf8')) : app(asked);

const without = leftOut.flatMap(({ title, names }) => names.map(name => ({ title, name })));
const isLeftOut = ({ id, file }) => outOfScope.test(file) || outOfScope.test(id) || leftOut.some(({ title }) => areas[areaOf(file.replace(/^vs\//, ''))] === title)
  || without.some(({ name }) => name.endsWith('*') ? id.startsWith(name.slice(0, -1)) : id === name);

/** One row for each command and key, with the places where it works. */
function table(items, inPlace) {
  const rows = new Map();
  for (const item of items) {
    // The app has names of its own for some commands.
    const own = ours.names[item.id] ?? item.id, key = written(item.key), name = own + ' ' + key;
    if (!rows.has(name)) rows.set(name, { id: item.id, own, key, file: item.file, whens: new Set(), places: new Map() });
    const row = rows.get(name);
    if (item.when) row.whens.add(item.when);
    for (const place of places) {
      const answer = inPlace(item, place);
      if (answer !== false) row.places.set(place.name, row.places.get(place.name) || answer);
    }
  }
  return rows;
}

/** Takes away the places where a later command always gets the key. */
function shadow(rows) {
  for (const same of Map.groupBy(rows.values(), row => row.key).values()) {
    for (const { name } of places) {
      const last = same.findLastIndex(row => row.places.get(name) === true);
      for (const row of same.slice(0, Math.max(last, 0))) row.places.delete(name);
    }
  }
  for (const [name, row] of rows) if (!row.places.size) rows.delete(name);
}

const results = {};
for (const system of Object.values(systems)) {
  const all = table(theirs[system].keys.filter(item => !isLeftOut(item)),
    (item, place) => holds(textOnly.includes(item.id) ? 'inputFocus' : item.when, name => fact(place, name, system)));
  const wanted = new Map([...all].map(([name, row]) => [name, { ...row, places: new Map(row.places) }]));
  shadow(wanted);
  const own = table(ours[system], (item, place) => {
    if (item.when) return holds(item.when, name => fact(place, name, system));
    return item.list ? place.tables.includes(item.list) : reaches(item.place, place.elements);
  });
  const known = Map.groupBy(own.values(), row => row.own);
  const result = results[system] = { total: wanted.size, missing: [], other: [], condition: [], extra: [] };
  for (const [name, row] of wanted) {
    const mine = own.get(name);
    if (!mine) result[known.has(row.own) ? 'other' : 'missing'].push({ ...row, have: known.get(row.own)?.map(row => row.key) });
    else {
      const lost = [...row.places].filter(([place, sure]) => sure && !mine.places.has(place)).map(([place]) => place);
      if (lost.length) result.condition.push({ ...row, lost });
    }
  }
  for (const [name, row] of own) if (!all.has(name)) result.extra.push(row);
}
if (option('json')) {
  const plain = (key, value) => value instanceof Map ? [...value.keys()] : value instanceof Set ? [...value] : value;
  writeFileSync(option('json'), JSON.stringify(results, plain, 1));
}

// A reason stands for a command, for one key of it, or for all that begin alike.
const used = new Set();
const fits = (name, row) => name.endsWith('*') ? row.id.startsWith(name.slice(0, -1)) : name === row.id || name === row.id + ' ' + row.key;
const reason = row => keyReasons.find(({ names }) => {
  const found = names.find(name => fits(name, row));
  return found && used.add(found);
});
const kinds = {
  missing: 'Missing', other: 'Another key', condition: 'Fewer places', extra: 'Only here',
};
const names = Object.keys(results);
/** The same row of all systems, as `command: key (systems)`. */
function lines(kind, say) {
  const rows = new Map();
  for (const system of names) for (const row of results[system][kind]) {
    if (reason(row)) continue;
    const text = say(row);
    if (!rows.has(text)) rows.set(text, { file: row.file, systems: [] });
    rows.get(text).systems.push(system === 'Mac' ? 'macOS' : system);
  }
  const parts = Map.groupBy([...rows], ([, { file }]) => file ? areaOf(file.replace(/^vs\//, '')) : 'this app');
  return [...parts].sort(([a], [b]) => a < b ? -1 : 1).flatMap(([part, rows]) => [
    `<details><summary>${part} · ${rows.length}</summary>`, '',
    ...rows.map(([text, { systems }]) => `- ${text}${systems.length < names.length ? ` (${systems.join(', ')})` : ''}`).sort(), '', '</details>', '',
  ]);
}
const code = text => '`' + text.replaceAll('`', '`` ` ``') + '`';
const some = list => list.length > 6 ? `${list.slice(0, 6).join(', ')} and ${list.length - 6} more places` : list.join(', ');
const open = (system, kind) => results[system][kind].filter(row => !reason(row)).length;
const summary = [
  `| Code OSS ${version} | Keys | ${Object.values(kinds).join(' | ')} | On purpose |`, '| --- | ---: | ---: | ---: | ---: | ---: | ---: |',
  ...names.map(system => {
    const all = Object.keys(kinds).reduce((sum, kind) => sum + results[system][kind].length, 0);
    const left = Object.keys(kinds).map(kind => open(system, kind));
    return `| ${system === 'Mac' ? 'macOS' : system} | ${results[system].total} | ${left.join(' | ')} | ${all - left.reduce((a, b) => a + b)} |`;
  }),
].join('\n');
const report = [
  '# Default keys', '',
  'Generated by `npm run keys --prefix host` from the pinned Code OSS sources and from the tables of the app. Built-in Chat, agents,'
  + ' telemetry and Microsoft account services are left out. The keys of the built-in extensions are not in it either: the app reads'
  + ' the same manifests. A place is what has the keyboard, such as the text of an editor or a'
  + ' terminal. Conditions that ask for more than the place are not compared.', '', summary, '',
  '## Missing', '', 'The command has no default key here.', '', ...lines('missing', row => `${code(row.id)}: ${code(row.key)}`),
  '## Another key', '', 'The command has a default key here, but not this one.', '',
  ...lines('other', row => `${code(row.id)}: ${code(row.key)}. Here ${row.have.map(code).join(', ')}`),
  '## Fewer places', '', 'The key is there, but does not work in some places.', '',
  ...lines('condition', row => `${code(row.id)}: ${code(row.key)}. Not in ${some(row.lost)}.`),
  '## Only here', '', 'VS Code does not have this key, or registers it in a way that the comparison does not see.', '',
  ...lines('extra', row => `${code(row.id)}: ${code(row.key)}`),
  '## On purpose', '', ...keyReasons.map(({ why, names }) => `- ${names.map(code).join(', ')}: ${why}`), '',
].join('\n');
const useless = keyReasons.flatMap(({ names }) => names).filter(name => !used.has(name));
if (useless.length) console.log('No longer needed in key-reasons.mjs: ' + useless.join(', '));
if (process.argv.includes('--write')) writeFileSync('protocol/keys.md', report);
console.log(summary);
