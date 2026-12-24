// Compare the commands and settings that Code OSS declares with the ones this
// editor has. The names of Code OSS come from its pinned sources. The app and
// the extension host are asked for theirs, because many are put together at
// run time. A known name can still behave differently, which only tests show.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { version } from '../code-oss.mjs';
import { launch, project } from '../test/helpers.mjs';
import { declared, files } from './declared.mjs';
import { areas, buttons, direct, leftOut, reasons } from './left-out.mjs';

process.chdir(join(import.meta.dirname, '..'));
const vscode = readdirSync('.cache').find(name => name.startsWith('microsoft-vscode-'));
// Chat, agents, telemetry and Microsoft services are out of scope.
const scope = /chat|copilot|agent|canvases|telemetry|survey|sessions[\\/]|aiToolUsage|limitIndicator|emergency|editSessions|settingsSync|userDataSync/i;
const names = declared(join('.cache', vscode, 'src/vs'), scope);
const groups = leftOut.map(group => ({ ...group, found: [] }));
// The buttons of messages and pages count with the commands.
for (const [id, { kind, area }] of names.others) {
  if (kind === 'button') names.commands.set(id, area);
  else groups[0].found.push(id);
}

/** The names that the app knows. The first time this builds its tests. */
function app() {
  const folder = mkdtempSync(join(tmpdir(), 'code-gpui-names-')), path = join(folder, 'names.json');
  try {
    writeFileSync(path, JSON.stringify([...names.commands.keys()]));
    const { status, error } = spawnSync('cargo', ['test', '--locked', '--quiet', 'names_for_the_comparison_with_code_oss'],
      { cwd: '..', env: { ...process.env, CODE_GPUI_NAMES: path }, stdio: ['ignore', 'ignore', 'inherit'] });
    if (status !== 0) throw error ?? new Error('The app did not answer');
    const { commands, settings } = JSON.parse(readFileSync(path, 'utf8'));
    return { commands: new Set(commands), settings: new Set(settings) };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** The commands that the host has while an extension runs. */
async function host() {
  const cleanup = [], t = { after: action => cleanup.unshift(action) };
  try {
    const running = await launch(t, project(t), resolve('test/multi-cursor-fixture'));
    await running.next('menus');
    running.command('test.allCommands');
    return new Set(await running.message());
  } finally {
    for (const action of cleanup) await action();
  }
}

/** The settings that the code reads, whole or put together with their group. */
function read() {
  // These files only list settings, for example for the export of a profile.
  const lists = /application-settings|profile-data|schemas\.mjs|[\\/]extensions\.mjs|smoke|probe|tests\.rs/;
  const texts = [...files('../src', /\.rs$/), ...files('src', /\.(mjs|json)$/), ...files('builtin', /\.(cjs|mjs|json)$/)]
    .filter(path => !lists.test(path)).map(path => readFileSync(path, 'utf8').split(/\n#\[cfg\(test\)\]\nmod \w+ \{/)[0]);
  const quoted = (text, id) => ['"', "'", '`'].some(quote => text.includes(quote + id + quote));
  return id => texts.some(text => quoted(text, id) || [...id.matchAll(/\./g)].some(({ index }) => {
    const group = id.slice(0, index + 1);
    return [`"${group}{`, `'${group}' +`, `\`${group}\${`].some(start => text.includes(start)) && quoted(text, id.slice(index + 1));
  }));
}

const own = app(), running = await host(), reads = read();
const has = (path, text) => readFileSync(join('..', path), 'utf8').includes(text);
for (const [id, path] of direct) if (!has(path, id)) throw new Error(`${path} no longer has ${id}`);
for (const [id, [path, label]] of buttons) if (!has(path, `"${label}"`) && !has(path, `"${label} `)) throw new Error(`${path} no longer has the button ${label} of ${id}`);
const systems = ['linux', 'osx', 'windows'];
// The app has the rows of its own system only.
const twins = id => systems.some(system => id.endsWith('.' + system))
  ? systems.map(system => id.replace(/\w+$/, system)) : [id];
const known = {
  commands: id => own.commands.has(id) || running.has(id) || direct.has(id) || buttons.has(id),
  settings: id => twins(id).some(id => own.settings.has(id)) || reads(id),
};

const outside = (id, area) => groups.find(({ title, names }) => areas[area] === title
  || names.some(name => name.endsWith('*') ? id.startsWith(name.slice(0, -1)) : id === name));
const sorted = [...names.commands].sort(([a], [b]) => a < b ? -1 : 1);
const lists = [['commands', sorted], ['settings', [...names.settings].sort(([a], [b]) => a < b ? -1 : 1)]].map(([kind, items]) => {
  const rows = new Map();
  let total = 0, missing = 0;
  for (const [id, area] of items) {
    const has = known[kind](id), group = !has && outside(id, area);
    if (group) {
      group.found.push(id);
      continue;
    }
    if (!rows.has(area)) rows.set(area, { total: 0, missing: [] });
    const row = rows.get(area);
    total++;
    row.total++;
    if (!has) {
      missing++;
      row.missing.push(id);
    }
  }
  return { kind, total, missing, rows: [...rows].sort(([a, x], [b, y]) => y.missing.length - x.missing.length || (a < b ? -1 : 1)) };
});
const useless = groups.flatMap(({ names, found }) => names.filter(name => !found.some(id => id.startsWith(name.replace(/\*$/, '')))));
const missing = new Set(lists.flatMap(({ rows }) => rows.flatMap(([, row]) => row.missing)));
useless.push(...reasons.flatMap(({ names }) => names.filter(id => !missing.has(id))));
if (useless.length) console.log('No longer needed in left-out.mjs: ' + useless.join(' '));

const code = ids => ids.map(id => '`' + id + '`').join(', ');
const percent = ({ total, missing }) => ((total - missing) / total * 100).toFixed(1) + '%';
const summary = [
  `| Code OSS ${version} | Known by name | Missing |`, '| --- | ---: | ---: |',
  ...lists.map(list => `| ${list.kind === 'commands' ? 'Commands' : 'Settings'} | ${list.total - list.missing}/${list.total} (${percent(list)}) | ${list.missing} |`),
].join('\n');
const hidden = [...names.settings.keys()].filter(id => !twins(id).some(id => own.settings.has(id)) && reads(id)).sort();
const report = [
  '# Commands and settings', '',
  'Generated by `npm run parity --prefix host` from the pinned Code OSS sources. Built-in Chat, agents, telemetry and'
  + ' Microsoft account services are left out. A command counts as known when the app or the extension host has it, and a'
  + ' setting when the app has a row for it or reads it. That does not show that it behaves the same.', '', summary, '',
  ...lists.flatMap(({ kind, rows }) => [
    `## Missing ${kind}`, '',
    ...rows.filter(([, row]) => row.missing.length).flatMap(([area, row]) => [
      `<details><summary>${area} · ${row.missing.length} of ${row.total}</summary>`, '', code(row.missing), '', '</details>', '',
    ]),
  ]),
  '## Why some are missing', '', ...reasons.flatMap(({ why, names }) => [`- ${code(names)}: ${why}`]), '',
  '## Settings without a row', '',
  'These work in `settings.json`. The Settings page does not list them, or only on another system.', '', code(hidden), '',
  '## Not for this app', '',
  'These names are in the sources of Code OSS too. They have no use here, so the tables above do not count them.', '',
  ...groups.filter(({ found }) => found.length).flatMap(({ title, why, found }) => [
    `<details><summary>${title} · ${found.length}</summary>`, '', why, '', code(found.sort()), '', '</details>', '',
  ]),
].join('\n');
if (process.argv.includes('--write')) {
  writeFileSync('protocol/parity.md', report);
  const page = readFileSync('../ROADMAP.md', 'utf8').replaceAll('\r\n', '\n');
  const [before, rest] = page.split('<!-- parity:start -->');
  if (rest) writeFileSync('../ROADMAP.md', before + '<!-- parity:start -->\n' + summary + '\n' + rest.slice(rest.indexOf('<!-- parity:end -->')));
} else if (process.argv.includes('--print')) {
  console.log(report);
  process.exit();
}
console.log(summary);
for (const { kind, rows } of lists) {
  console.log(`\nMissing ${kind}: ` + rows.filter(([, row]) => row.missing.length).map(([area, row]) => `${area} ${row.missing.length}`).join(', '));
}
console.log(`\nNot for this app: ${groups.reduce((sum, { found }) => sum + found.length, 0)}`);
