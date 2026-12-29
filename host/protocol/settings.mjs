// Compare the settings that Code OSS registers with the rows of the Settings
// page. `--write` first writes down what the page takes from VS Code as it is:
// scopes, tags, limits of numbers, patterns and the usual values of each system.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { source, version } from '../code-oss.mjs';
import { emptyValue } from '../src/empty-value.mjs';
import { outOfScope } from './key-reasons.mjs';
import { leftOut, reasons } from './left-out.mjs';
import { registered, systems } from './registered.mjs';
import { settingReasons } from './setting-reasons.mjs';

process.chdir(join(import.meta.dirname, '..'));
const list = '../src/workbench/settings/registered.json';
const scopes = [, 'application', 'machine', 'application-machine', 'window', 'resource', 'language-overridable', 'machine-overridable'];
// This editor doesn't have what these are for.
const foreign = /^(agents?|agentsVoice|chat|github|inlineChat|mcp|sessions|telemetry)\./;
const option = name => process.argv.find(arg => arg.startsWith(`--${name}=`))?.slice(name.length + 3);
const write = process.argv.includes('--write');

/** The rows of the app. The first time this builds its tests. */
function app() {
  const folder = mkdtempSync(join(tmpdir(), 'code-gpui-settings-')), path = join(folder, 'settings.json');
  try {
    const { status, error } = spawnSync('cargo', ['test', '--locked', '--quiet', 'settings_for_the_comparison_with_code_oss'],
      { cwd: '..', env: { ...process.env, CODE_GPUI_SETTINGS: path }, stdio: ['ignore', 'ignore', 'inherit'] });
    if (status !== 0) throw error ?? new Error('The app did not answer');
    return JSON.parse(readFileSync(path, 'utf8'));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

const sorted = value => Array.isArray(value) ? value.map(sorted) : value && typeof value === 'object'
  ? Object.fromEntries(Object.entries(value).sort(([a], [b]) => a < b ? -1 : 1).map(([key, value]) => [key, sorted(value)])) : value ?? null;
const same = (a, b) => JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));
const usual = item => item.default === undefined ? emptyValue(item.type) : item.default;
const isOld = item => !!(item.deprecationMessage || item.markdownDeprecationMessage || item.deprecated);
const numeric = type => [type].flat().find(type => type === 'number' || type === 'integer');

const theirs = option('registered') ? JSON.parse(readFileSync(option('registered'), 'utf8')) : await registered();
// The app does the work of the Git extension itself.
const { capabilities, contributes: { configuration: { properties } } } = JSON.parse(readFileSync(resolve(source, 'extensions/git/package.json'), 'utf8'));
const distrusted = capabilities?.untrustedWorkspaces?.restrictedConfigurations ?? [];
const git = Object.entries(properties).map(([id, { scope = 'window', ...item }]) =>
  ({ id, ...item, scope: scopes.indexOf(scope), ...distrusted.includes(id) && { restricted: true } }));
const known = Object.fromEntries(Object.values(systems).map(system =>
  [system, new Map([...theirs[system].settings, ...git].filter(({ id }) => !foreign.test(id) && (!outOfScope.test(id) || id === 'workbench.browser.userAgent')).map(item => [item.id, item]))]));

const used = new Set();
const fits = (name, id) => name.endsWith('*') ? id.startsWith(name.slice(0, -1)) : name === id;
const reasonFor = (what, id) => settingReasons.find(entry => {
  const found = entry.what.split(' ').includes(what) && entry.names.find(name => fits(name, id));
  return found && used.add(what + ' ' + found);
});

/** Words for the filter `@tag:`. Those of experiments of Microsoft say nothing here. */
const tagsOf = ({ tags = [], restricted }) =>
  [...tags.filter(tag => !/^onExp$/i.test(tag)), ...restricted ? ['requireTrustedWorkspace'] : []];

/** What the page takes over. A default that differs on purpose is not in it. */
function facts(item, own, ownScope) {
  const kind = !item.enum && numeric(item.type), text = !item.enum && [item.type].flat().includes('string'), tags = tagsOf(item);
  return {
    ...!ownScope && { scope: scopes[item.scope] }, ...tags.length && { tags }, ...kind && { kind }, ...kind && [item.type].flat().includes('null') && { nullable: true },
    ...kind && Object.fromEntries([['minimum', 'minimum'], ['maximum', 'maximum'], ['exclusiveMinimum', 'above'], ['exclusiveMaximum', 'below']]
      .filter(([name]) => item[name] !== undefined).map(([name, own]) => [own, item[name]])),
    ...text && item.pattern && { pattern: item.pattern }, ...text && item.pattern && item.patternErrorMessage && { patternError: item.patternErrorMessage },
    ...isOld(item) && { old: true }, ...!own && { default: usual(item) },
  };
}
const without = [...leftOut, ...reasons].flatMap(({ names }) => names);
const isLeftOut = id => without.some(name => fits(name, id));
const [first, ...rest] = Object.keys(known);
// Rows that only another system has are in it too.
const rows = new Map((option('app') ? JSON.parse(readFileSync(option('app'), 'utf8')) : app()).map(row => [row.id, row]));
const isMissing = item => {
  const reason = reasonFor('missing', item.id);
  return isLeftOut(item.id) || isOld(item) || reason && !reason.elsewhere;
};
const table = [...known[first].values()].filter(item => rows.has(item.id) || !isMissing(item)).map(item => {
  const own = ['default', 'scope'].map(what => !!reasonFor(what, item.id)), base = facts(item, ...own), names = Object.keys(base);
  const without = Object.keys(known).filter(system => known[system].get(item.id).included === false);
  if (without.length) base.without = without.map(system => system.toLowerCase());
  for (const system of rest) {
    const other = facts(known[system].get(item.id), ...own);
    const change = Object.entries(other).filter(([name, value]) => !same(value, base[name]));
    if (names.some(name => !(name in other))) throw new Error(`${item.id} has less on ${system}`);
    if (change.length) base[system.toLowerCase()] = Object.fromEntries(change);
  }
  return [item.id, base];
}).sort(([a], [b]) => a < b ? -1 : 1);
if (write) writeFileSync(list, '{\n' + table.map(([id, facts]) => `${JSON.stringify(id)}: ${JSON.stringify(facts)}`).join(',\n') + '\n}\n');

const here = known[systems[process.platform]];

const kinds = {
  missing: ['Not on the page', 'The page has no row for it.'],
  default: ['Default', 'It starts with another value.'],
  values: ['Values', 'VS Code has more values, or other ones.'],
  type: ['Type', 'The page takes another type of value.'],
  scope: ['Scope', 'Other files can have it, or another file decides.'],
  limits: ['Limits', 'A limit of a number, a pattern or the mark of an old setting differs.'],
  extra: ['Only here', 'VS Code does not register it while it starts.'],
};
const code = value => '`' + String(value).replaceAll('`', '`` ` ``') + '`';
const short = value => { const text = JSON.stringify(value) ?? 'nothing'; return code(text.length > 120 ? text.slice(0, 120) + '…' : text); };

/** What a row takes, in the words of a schema. */
function typeOf(row) {
  if (row.kind !== 'native') return row.kind;
  const types = new Set(row.choices.map(value => value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value));
  return [...types].join(' or ');
}
/** What a list or an object has inside. */
function parts(item, { entry, fields }) {
  const names = Object.keys(item.properties ?? {}), less = names.filter(name => !fields.includes(name));
  if (fields.length && less.length) return `no field for ${short(less)}`;
  const all = [item.items, item.additionalProperties, ...Object.values(item.patternProperties ?? {})].filter(part => part && typeof part === 'object');
  if (!entry || !all.length) return;
  const inside = part => [part.type ?? (part.enum ? [...new Set(part.enum.map(value => typeof value))] : (part.anyOf ?? part.oneOf ?? []).flatMap(inside))].flat();
  const types = [...new Set(all.flatMap(inside))];
  if (types.length && !types.includes(entry.kind) && !(entry.kind === 'integer' && types.includes('number'))) return `${types.map(code).join(' or ')} inside, here ${code(entry.kind)}`;
  const values = all.flatMap(part => part.enum ?? []), missing = values.filter(value => !entry.choices.some(own => same(own, value)));
  if (entry.choices.length && missing.length) return `missing inside ${short(missing)}`;
}
function* differences(item, row) {
  const own = systems[process.platform].toLowerCase();
  const { [own]: change, windows, mac, linux, ...base } = Object.fromEntries(table)[item.id];
  const wanted = { ...base, ...change };
  if (!same(row.default, usual(item)) && (row.default !== null || item.default !== undefined)) yield ['default', `${short(usual(item))}, here ${short(row.default)}`];
  const choices = [item.type].flat().includes('array') ? undefined : item.enum;
  if (choices?.length) {
    const less = choices.filter(value => !row.choices.some(own => same(own, value)));
    const more = row.choices.filter(value => value !== null && !choices.some(their => same(their, value)));
    if (less.length || more.length) yield ['values', [less.length && `missing ${short(less)}`, more.length && `only here ${short(more)}`].filter(Boolean).join(', ')];
  } else {
    const types = [item.type ?? (item.anyOf ?? item.oneOf ?? item.allOf ?? []).map(part => part.type ?? 'any of a list')].flat(2);
    const mine = typeOf(row);
    const fine = row.kind === 'json' || types.includes(mine) && !row.choices.length || mine === 'boolean' && types.length === 1 && types[0] === 'boolean';
    if (!fine) yield ['type', `${types.map(code).join(' or ')}, here ${row.choices.length ? 'one of ' + short(row.choices) : code(mine)}`];
  }
  if (row.parts) {
    const wrong = parts(item, row.parts);
    if (wrong) yield ['type', wrong];
  }
  if (row.scope !== scopes[item.scope]) yield ['scope', `${code(scopes[item.scope])}, here ${code(row.scope)}`];
  const limits = [];
  for (const name of ['minimum', 'maximum', 'above', 'below', 'pattern']) {
    if (!row.choices.length && (wanted[name] ?? null) !== row[name] && (row.kind !== 'native')) limits.push(`${name} ${short(wanted[name])}, here ${short(row[name])}`);
  }
  if (!!wanted.old !== row.deprecated) limits.push(wanted.old ? 'old in VS Code' : 'old here');
  if (limits.length) yield ['limits', limits.join('; ')];
}

const found = Object.fromEntries(Object.keys(kinds).map(kind => [kind, []]));
let total = 0, onPurpose = 0;
const note = (kind, id, text) => {
  if (reasonFor(kind, id)) onPurpose++;
  else found[kind].push([id, text]);
};
for (const item of here.values()) {
  const row = rows.get(item.id);
  if (!row && (isLeftOut(item.id) || item.included === false || isOld(item))) continue;
  total++;
  if (!row) note('missing', item.id, short(usual(item)));
  else for (const [kind, text] of differences(item, row)) note(kind, item.id, text);
}
for (const id of rows.keys()) if (!here.has(id)) note('extra', id, '');
const names = settingReasons.flatMap(({ what, names }) => what.split(' ').flatMap(what => names.map(name => what + ' ' + name)));
const useless = names.filter(name => !used.has(name));
if (useless.length) console.log('No longer needed in setting-reasons.mjs: ' + useless.join(', '));

const summary = [
  `| Code OSS ${version} | Settings | ${Object.values(kinds).map(([title]) => title).join(' | ')} | On purpose |`,
  `| --- |${' ---: |'.repeat(Object.keys(kinds).length + 2)}`,
  `| | ${total} | ${Object.values(found).map(list => list.length).join(' | ')} | ${onPurpose} |`,
].join('\n');
const report = [
  '# Settings', '',
  'Generated by `npm run settings --prefix host` from the pinned Code OSS sources and from the rows of the Settings page. Settings of Chat, agents, telemetry'
  + ' and Microsoft account services are left out, and so are those with a reason in [the list of names](parity.md). The page takes scopes, limits, patterns and the defaults of each system from'
  + ' [a list](../../src/workbench/settings/registered.json) that the same command writes. It does not show what a setting does.', '',
  'Many settings only count in a trusted folder in VS Code. Here no setting of a folder counts without trust, so there is nothing to compare.'
  + ' [A test](../test/policies.test.mjs) compares the settings that an administrator can fix.', '', summary, '',
  ...Object.entries(kinds).flatMap(([kind, [title, about]]) => [`## ${title}`, '', about, '', ...found[kind].map(([id, text]) => `- ${code(id)}${text && ': ' + text}`), '']),
  '## On purpose', '', ...settingReasons.map(({ what, why, names }) => `- ${names.map(code).join(', ')} (${what.split(' ').map(kind => kinds[kind][0].toLowerCase()).join(', ')}): ${why}`), '',
].join('\n').replace(/\n{3,}/g, '\n\n');
if (write) writeFileSync('protocol/settings.md', report);
if (option('json')) writeFileSync(option('json'), JSON.stringify(found, null, 1));
console.log(summary);
