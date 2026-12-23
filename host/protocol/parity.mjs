// Compare the commands and settings that Code OSS declares with the ones this
// editor knows. It reads the pinned sources, so it finds what is missing by
// name. A known name can still behave differently, which only tests can show.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { version } from '../code-oss.mjs';
import { launch, project } from '../test/helpers.mjs';

process.chdir(join(import.meta.dirname, '..'));
const vscode = readdirSync('.cache').find(name => name.startsWith('microsoft-vscode-'));
const upstream = join('.cache', vscode, 'src/vs');
const skipped = /^(test|node_modules|dist|\.cache)$/;
// Chat, agents, telemetry and Microsoft services are out of scope.
const scope = /chat|copilot|agent|canvases|telemetry|survey|sessions[\\/]|aiToolUsage|limitIndicator|emergency|editSessions|settingsSync|userDataSync/i;
const areas = {
  parts: 'workbench', codeEditor: 'editor', browser: 'workbench', actions: 'workbench', config: 'editor', common: 'editor options',
  'electron-browser': 'windows',
};

function* files(dir, ext) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!skipped.test(entry.name)) yield* files(path, ext);
    } else if (ext.test(entry.name)) yield path;
  }
}

function declared() {
  const commands = new Map(), settings = new Map();
  const prefix = ['workbench\\.(?:action|files\\.action|view|panel|debug|extensions|scm|profiles|trust|explorer|editor)',
    'editor\\.(?:action|fold|unfold|toggle|debug)', 'search\\.action', 'cursor', 'delete',
    ...['debug', 'testing', 'notebook', 'list', 'timeline', 'merge', 'mergeEditor', 'scm', 'files?', 'interactive',
      'repl', 'breadcrumbs', 'outline', 'markers', 'problems', 'markdown'].map(name => name + '\\.')].join('|');
  const command = new RegExp(`(?:\\bid:\\s*|ID\\s*=\\s*|Id\\s*=\\s*|registerCommand\\(\\s*|COMMAND\\w*\\s*=\\s*|super\\(\\s*)`
    + `['"\`]((?:${prefix})[A-Za-z0-9_.-]+)['"\`]|^\\s+[A-Z]\\w+\\s*=\\s*'(workbench\\.action\\.[A-Za-z0-9_.-]+)'`, 'gm');
  const owner = '(?:editor|workbench|files|search|terminal|debug|scm|git|explorer|window|zenMode|problems|breadcrumbs|outline'
    + '|timeline|notebook|testing|diffEditor|mergeEditor|output|comments|markdown|extensions|task|update|security'
    + '|accessibility|multiDiffEditor|emmet|interactiveWindow|http|keyboard|launch)';
  // A key of a configuration object, or a named constant used as one.
  const setting = new RegExp(`^\\s*'(${owner}\\.[A-Za-z0-9.-]+)'\\s*:\\s*\\{|^\\s*\\w+\\s*[=:]\\s*'(terminal\\.integrated\\.[A-Za-z0-9.-]+|(?:notebook|interactiveWindow)\\.[A-Za-z0-9.-]+)',?;?$`, 'gm');
  for (const path of files(upstream, /\.ts$/)) {
    const name = relative(upstream, path).replaceAll('\\', '/');
    if (scope.test(name)) continue;
    const text = readFileSync(path, 'utf8');
    const part = name.match(/(?:contrib|parts|services)\/([^/]+)/)?.[1] ?? name.split('/')[1];
    const area = areas[part] ?? (part ?? 'base').replace(/Contrib$|\.ts$/, '');
    const add = (map, id) => { if (!scope.test(id) && !id.endsWith('.') && !map.has(id)) map.set(id, area); };
    for (const match of text.matchAll(command)) add(commands, match[1] ?? match[2]);
    if (/configuration|contribution|common\/config|terminal\.ts$|notebookCommon/i.test(name)) {
      for (const match of text.matchAll(setting)) add(settings, match[1] ?? match[2]);
    }
    if (name.endsWith('common/config/editorOptions.ts')) {
      // An option without a description is not a setting. Pages that embed
      // the editor use it. A group has settings with names of their own.
      const start = /(new Editor\w*(?:Option|Enum\w*)(?:<[^(]*>)?|super)\(\s*EditorOption\.\w+,\s*'(\w+)'/g;
      for (const { 1: kind, 2: id, index } of text.matchAll(start)) {
        const end = kind === 'super' ? /\);\r?\n/ : /\)\),?\r?\n/;
        const option = text.slice(index).split(end, 1)[0];
        if (/description:/i.test(option) && !/^\s*'editor\./m.test(option)) add(settings, 'editor.' + id);
      }
    }
  }
  return { commands, settings };
}

// Some IDs are put together at run time, so ask a running host for its list.
async function known() {
  let text = '';
  const sources = [...files('../src', /\.rs$/), ...files('src', /\.(mjs|json)$/), ...files('builtin', /\.(cjs|mjs|json)$/)];
  for (const path of sources) if (!/smoke|probe|tests\.rs/.test(path)) text += readFileSync(path, 'utf8') + '\n';
  const cleanup = [], t = { after: action => cleanup.unshift(action) };
  try {
    const host = await launch(t, project(t), resolve('test/multi-cursor-fixture'));
    await host.next('menus');
    host.command('test.allCommands');
    const commands = new Set(await host.message());
    return id => commands.has(id) || ['"', "'", '`'].some(quote => text.includes(quote + id + quote));
  } finally {
    for (const action of cleanup) await action();
  }
}

const has = await known();
const lists = Object.entries(declared()).map(([kind, items]) => {
  const rows = new Map();
  for (const [id, area] of [...items].sort(([a], [b]) => a < b ? -1 : 1)) {
    if (!rows.has(area)) rows.set(area, { total: 0, missing: [] });
    const row = rows.get(area);
    row.total++;
    if (!has(id)) row.missing.push(id);
  }
  const missing = [...rows.values()].reduce((sum, row) => sum + row.missing.length, 0);
  return { kind, total: items.size, missing, rows: [...rows].sort(([a, x], [b, y]) => y.missing.length - x.missing.length || (a < b ? -1 : 1)) };
});
const percent = ({ total, missing }) => ((total - missing) / total * 100).toFixed(1) + '%';
const summary = [
  `| Code OSS ${version} | Known by name | Missing |`, '| --- | ---: | ---: |',
  ...lists.map(list => `| ${list.kind === 'commands' ? 'Commands' : 'Settings'} | ${list.total - list.missing}/${list.total} (${percent(list)}) | ${list.missing} |`),
].join('\n');
const report = [
  '# Commands and settings', '',
  'Generated by `npm run parity --prefix host` from the pinned Code OSS sources. Built-in Chat, agents, telemetry and'
  + ' Microsoft account services are left out. A name counts as known when this editor refers to it. That does not show'
  + ' that it behaves the same.', '', summary, '',
  ...lists.flatMap(({ kind, rows }) => [
    `## Missing ${kind}`, '',
    ...rows.filter(([, row]) => row.missing.length).flatMap(([area, row]) => [
      `<details><summary>${area} · ${row.missing.length} of ${row.total}</summary>`, '',
      row.missing.map(id => '`' + id + '`').join(', '), '', '</details>', '',
    ]),
  ]),
].join('\n');
if (process.argv.includes('--write')) {
  writeFileSync('protocol/parity.md', report);
  const page = readFileSync('../ROADMAP.md', 'utf8').replaceAll('\r\n', '\n');
  const [before, rest] = page.split('<!-- parity:start -->');
  if (rest) writeFileSync('../ROADMAP.md', before + '<!-- parity:start -->\n' + summary + '\n' + rest.slice(rest.indexOf('<!-- parity:end -->')));
}
console.log(summary);
for (const { kind, rows } of lists) {
  console.log(`\nMissing ${kind}: ` + rows.filter(([, row]) => row.missing.length).map(([area, row]) => `${area} ${row.missing.length}`).join(', '));
}
