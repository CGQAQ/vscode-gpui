import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { contract, path, review } from './contract.mjs';
import { baseline, baselineOnly, excluded, traceSummary } from './scope.mjs';
import { version } from '../code-oss.mjs';

process.chdir(join(import.meta.dirname, '..'));
const runTests = process.argv.includes('--test');
const snapshot = 'protocol/coverage.md';
const json = file => JSON.parse(readFileSync(file, 'utf8'));
// The host only accepts folders spelled like URI.fsPath, with a lower case drive.
const temp = mkdtempSync(join(tmpdir(), 'gpui-protocol-')).replace(/^[A-Z]:/, drive => drive.toLowerCase());
const actors = contract();
// Only the Bash and Zsh integration tests reach these. They skip on Windows, so
// a Windows run names them instead of claiming or failing their coverage.
const unixShell = process.platform === 'win32' ? new Set(['MainThreadTerminalService.$registerQuickFixProvider',
  'MainThreadTerminalService.$startSendingCommandEvents', 'MainThreadTerminalService.$stopSendingCommandEvents',
  'MainThreadTerminalService.$unregisterQuickFixProvider', 'MainThreadTerminalShellIntegration.$executeCommand']) : new Set();
const node = (args, options) => execFileSync(process.execPath, args, options);

function inventory() {
  const file = join(temp, 'services.json');
  const workspace = join(temp, 'workspace');
  mkdirSync(workspace);
  node(['--import', './protocol/observe.mjs', 'dist/host.mjs', workspace], {
    timeout: 30000, input: '', env: { ...process.env,
      CODE_GPUI_PROTOCOL_INVENTORY: file, CODE_GPUI_DATA_DIR: join(temp, 'profile') },
  });
  const actual = json(file);
  assert.deepEqual(Object.keys(actual).sort(), Object.keys(actors).sort(), 'Protocol and bundle disagree');
  return actual;
}

function tests() {
  const trace = join(temp, 'trace');
  mkdirSync(trace);
  const files = readdirSync('test').filter(name => name.endsWith('.test.mjs')).map(name => join('test', name));
  node(['--test', '--test-concurrency=6', ...files], {
    env: { ...process.env, CODE_GPUI_PROTOCOL_TRACE: trace }, stdio: 'inherit',
  });
  const integration = new Set(), contract = new Set();
  for (const file of readdirSync(trace)) {
    const group = file.startsWith('contract-') ? contract : integration;
    for (const method of json(join(trace, file))) group.add(method);
  }
  for (const name of ['MainThreadCommands.$registerCommand', 'ExtHostConfiguration.$initializeConfiguration']) {
    assert.ok(integration.has(name), 'No integration trace for ' + name);
  }
  for (const name of ['MainThreadAuthentication.$removeSession', 'MainThreadPower.$isPowerSaveBlockerStarted',
    'MainThreadTesting.$addTestsToRun', 'MainThreadTesting.$appendOutputToRun',
    'MainThreadTesting.$appendTestMessagesInRun', 'MainThreadTesting.$updateTestStateInRun',
    'MainThreadTunnelService.$hasTunnelProvider', 'MainThreadTunnelService.$onFoundNewCandidates',
    'MainThreadTunnelService.$setCandidateFilter', 'MainThreadTunnelService.$setCandidatePortSource',
    'MainThreadTunnelService.$setRemoteTunnelService', 'ExtHostTunnelService.$applyCandidateFilter']) {
    assert.ok(contract.has(name), 'No RPC client trace for ' + name);
  }
  return { integration, contract };
}

function compare(services, calls) {
  const entries = [];
  for (const [actor, { side, methods }] of Object.entries(actors)) {
    const service = services[actor];
    for (const method of methods) {
      const source = service?.[method];
      const name = actor + '.' + method;
      const integration = calls?.integration.has(name);
      const contract = calls?.contract.has(name);
      entries.push({
        side, actor, method, excluded: excluded(actor, method),
        registered: !!source, review: source && side === 'MainContext' ? review(source) : undefined,
        reached: integration || contract, integration, contract,
      });
    }
  }
  return entries;
}

function summary(entries) {
  return entries.filter(e => e.registered).length + '/' + entries.length;
}

function syncRoadmap(entries, write) {
  const file = '../ROADMAP.md';
  const original = readFileSync(file, 'utf8');
  const marker = /<!-- protocol:start -->[\s\S]*?<!-- protocol:end -->/g;
  assert.equal(original.match(marker)?.length, 1, 'Expected one protocol table in ROADMAP.md');
  const lines = [
    '<!-- protocol:start -->',
    '| Code OSS ' + version + ' | Registered | Missing | Flagged for review |',
    '| --- | ---: | ---: | ---: |',
  ];
  for (const [side, label, rows] of [
    ['MainContext', 'Workbench', entries.filter(e => e.side === 'MainContext' && !e.excluded)],
    ['MainContext', 'Workbench (original baseline)', baseline(entries)],
    ['ExtHostContext', 'Extension host', entries.filter(e => e.side === 'ExtHostContext' && !e.excluded)],
  ]) {
    const missing = rows.filter(e => !e.registered).length;
    const review = side === 'MainContext' ? rows.filter(e => e.review).length : 'Upstream';
    const percent = (100 * (rows.length - missing) / rows.length).toFixed(1);
    lines.push('| ' + [label, summary(rows) + ' (' + percent + '%)', missing, review].join(' | ') + ' |');
  }
  lines.push('<!-- protocol:end -->');
  const updated = original.replace(marker, lines.join(original.includes('\r\n') ? '\r\n' : '\n'));
  if (updated === original) return;
  assert.ok(write, 'Roadmap coverage changed. Run npm run protocol and review the diff.');
  writeFileSync(file, updated);
}

function recordTrace(entries) {
  const file = '../ROADMAP.md';
  const original = readFileSync(file, 'utf8');
  const marker = /<!-- trace:start -->[\s\S]*?<!-- trace:end -->/g;
  assert.equal(original.match(marker)?.length, 1, 'Expected one trace summary in ROADMAP.md');
  const trace = traceSummary(entries, json('package.json').version);
  writeFileSync(file, original.replace(marker, ['<!-- trace:start -->', ...trace.split('\n'), '<!-- trace:end -->']
    .join(original.includes('\r\n') ? '\r\n' : '\n')));
}

function markdown(entries) {
  const lines = [
    '# Extension RPC coverage', '',
    'Generated from [Code OSS ' + version + '](https://github.com/microsoft/vscode/blob/' + version + '/' + path + ').',
    'Run `npm run protocol` in `host` to update this file. Run `npm run test:protocol` to check it and record actual dispatches in `.cache/protocol-report.json`.', '',
    'Registration means that the running receiver exposes a callable method. The review column flags simple empty, constant or identity handlers. Complex handlers can still be partial. A test reaching a receiver does not establish correct behavior for every argument.', '',
    'The [roadmap](../../ROADMAP.md#where-we-stand) separates calls from ordinary integration tests and extra calls from a [direct RPC client](../test/protocol-client.test.mjs). The report records both sources per method and counts their union once.', '',
    'Project scope excludes built-in Chat, agent comments, code mapping, the GitHub service, telemetry and the OAuth callback. Extension-provided models and generic authentication remain in scope.', '',
    '| Receiver | Registered / declared | In scope | In scope for review |',
    '| --- | ---: | ---: | ---: |',
  ];
  for (const side of ['MainContext', 'ExtHostContext']) {
    const all = entries.filter(e => e.side === side);
    const scoped = all.filter(e => !e.excluded);
    const check = side === 'MainContext' ? scoped.filter(e => e.review).length : 'Upstream';
    lines.push('| ' + side + ' | ' + summary(all) + ' | ' + summary(scoped) + ' | ' + check + ' |');
  }
  lines.push('', '## Main thread', '');
  const main = entries.filter(e => e.side === 'MainContext' && !e.excluded);
  const gaps = main.filter(e => !e.registered || e.review);
  if (gaps.length) {
    lines.push('The following table lists gaps in project scope. Interfaces without dollar-prefixed RPC methods do not affect totals.', '',
      '| Actor | Registered | Missing | Review |', '| --- | ---: | --- | --- |');
  } else {
    lines.push('All ' + main.length + ' in-scope workbench methods have handlers. There are no review flags. ' +
      'See the [roadmap](../../ROADMAP.md#where-we-stand) for test calls and remaining workflow checks.');
  }
  for (const actor of [...new Set(gaps.map(e => e.actor))].sort()) {
    const rows = main.filter(e => e.actor === actor);
    const missing = rows.filter(e => !e.registered).map(e => e.method);
    const pending = rows.filter(e => e.review).map(e => e.method + ' (' + e.review + ')');
    lines.push('| ' + [actor, summary(rows), missing.join(', '), pending.join(', ')].join(' | ') + ' |');
  }
  lines.push('', '## Original workbench baseline', '',
    'The original baseline has **' + summary(baseline(entries)) + '** registered methods. The following methods remain in that comparison and the raw totals. They are excluded from the project target.', '',
    '| Method | Reason |', '| --- | --- |');
  for (const [key, reason] of baselineOnly) {
    const [actor, method] = key.split('.');
    assert.ok(actors[actor]?.side === 'MainContext' && actors[actor].methods.includes(method),
      'Review obsolete scope exclusion ' + key);
    lines.push('| `' + key + '` | ' + reason + ' |');
  }
  return lines.join('\n') + '\n';
}

try {
  node(['build.mjs'], { stdio: 'inherit' });
  const receivers = inventory();
  const entries = compare(receivers);
  const report = markdown(entries);
  const write = process.argv.includes('--write');
  if (write) writeFileSync(snapshot, report);
  else assert.ok(readFileSync(snapshot, 'utf8').replaceAll('\r\n', '\n') === report,
    'Protocol coverage changed. Run npm run protocol and review the diff.');
  syncRoadmap(entries, write);
  const results = runTests ? compare(receivers, tests()) : entries;
  if (runTests) {
    const gaps = results.filter(m => m.side === 'MainContext' && !m.excluded && !m.reached).map(m => m.actor + '.' + m.method);
    assert.deepEqual(gaps.filter(name => !unixShell.has(name)), [], 'Missing workbench RPC coverage');
    assert.ok(!write || !gaps.length, 'Record traces on macOS or Linux, where every shell test runs.');
    if (gaps.length) console.log('Not checked on Windows (Unix shell tests):', gaps.join(', '));
  }
  if (runTests && write) recordTrace(results);
  writeFileSync('.cache/protocol-report.json', JSON.stringify({ version, methods: results }, null, 2) + '\n');
  for (const side of ['MainContext', 'ExtHostContext']) {
    const rows = results.filter(e => e.side === side);
    const scoped = rows.filter(e => !e.excluded);
    console.log(side, summary(rows), 'registered,', summary(scoped), 'in scope',
      ...(runTests ? [scoped.filter(e => e.reached).length, 'in scope reached in tests'] : []));
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
