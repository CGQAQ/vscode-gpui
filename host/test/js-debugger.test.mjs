// The debugger for Node.js by itself, with real programs.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { buildSync, transformSync } from 'esbuild';
import { logCode } from '../extensions/javascript-debug/breakpoints.mjs';
import { ownerBefore } from '../extensions/javascript-debug/completions.mjs';
import { matcher } from '../extensions/javascript-debug/glob.mjs';
import { listenFor, newAddress, readEnvironment, variables, words } from '../extensions/javascript-debug/launch.mjs';
import { SourceMap } from '../extensions/javascript-debug/source-map.mjs';
import { withTests } from '../extensions/javascript-debug/test-cli.mjs';
import { format } from '../extensions/javascript-debug/values.mjs';
import { Client, files } from './js-debug-client.mjs';

const require = createRequire(import.meta.url);
const same = path => process.platform === 'win32' ? path.toLowerCase() : path;

test('a program stops where it should and shows what it knows', async t => {
  const { dir, at } = files(t, { 'app.js': `const list = [1, 2, 3];
class Animal {
  #secret = 1;
  constructor(name) { this.name = name; }
  get loud() { return this.name.toUpperCase(); }
  speak(times) { return this.name.repeat(times); }
}
function sum(a, b) {
  const both = a + b;
  return both;
}
const tom = new Animal('Tom');
for (const n of list) {
  sum(n, 10);
}
console.log('hello %s', 'world', { a: 1, list });
const long = Array.from({ length: 250 }, (_, i) => i);
console.log(tom.speak(1) + tom.speak(2), long.length);
process.exitCode = 3;
` });
  const c = new Client(t), app = at('app.js');
  await c.start({ request: 'launch', program: 'app.js', cwd: dir }, { breakpoints: { [app]: [{ line: 9, condition: 'a > 1' }, { line: 14, logMessage: 'n is {n}, \\{x\\}' }] } });
  let stop = await c.stop();
  assert.deepEqual([stop.reason, stop.place, stop.hitBreakpointIds.length], ['breakpoint', 'sum app.js:9', 1]);
  assert.equal(same(stop.top.source.path), same(app));
  assert.match(c.output, /n is 1/);
  assert.equal((await c.next('breakpoint')).breakpoint.verified, true);
  // Inner files of Node are pale, and have texts.
  const inner = stop.frames.at(-1);
  assert.deepEqual([inner.source.name.startsWith('<node_internals>/'), inner.presentationHint], [true, 'subtle']);
  assert.match((await c.send('source', { source: inner.source, sourceReference: inner.source.sourceReference })).content, /prepareMainThreadExecution/);

  const { scopes: [local] } = await c.send('scopes', { frameId: stop.frameId });
  assert.deepEqual([local.name, local.presentationHint], ['Local', 'locals']);
  assert.deepEqual(await c.inside(local.variablesReference), { a: '2', b: '10', both: '<value unavailable>', this: 'global {global: global, clearImmediate: ƒ, setImmediate: ƒ, clearInterval: ƒ, clearTimeout: ƒ, …}' });
  assert.equal((await c.send('setVariable', { variablesReference: local.variablesReference, name: 'a', value: '40 + 1' })).value, '41');
  assert.equal(await c.value('a + b', stop.frameId), '51');
  await assert.rejects(c.value('nope', stop.frameId, 'repl'), /^Error: Uncaught ReferenceError: nope is not defined$/);
  // Resting the mouse on a name must not change anything.
  await assert.rejects(c.value('a = 5', stop.frameId, 'hover'), /side-effect/);

  const outer = stop.frames[1].id;
  const cat = await c.send('evaluate', { expression: 'tom', frameId: outer, context: 'repl' });
  assert.deepEqual([cat.result, cat.type], ["Animal {#secret: 1, name: 'Tom'}", 'Animal']);
  const parts = (await c.send('variables', { variablesReference: cat.variablesReference })).variables;
  assert.deepEqual(parts.map(({ name, value, evaluateName }) => [name, value, evaluateName]), [['name', "'Tom'", 'tom.name'], ['#secret', '1', 'tom.#secret'], ['[[Prototype]]', 'Object', undefined]]);
  const methods = (await c.send('variables', { variablesReference: parts[2].variablesReference })).variables;
  assert.deepEqual(methods.map(({ name, value }) => [name, value]).slice(0, 3), [['constructor', 'class Animal'], ['loud', '(...)'], ['speak', 'ƒ speak(times)']]);
  assert.equal(methods[1].presentationHint.lazy, true);
  assert.equal(await c.value('({ b: { c: [1] } })', outer, 'clipboard'), '{\n  b: {\n    c: [\n      1,\n    ],\n  },\n}');
  assert.equal(await c.value('{ a: 1 }', outer, 'repl'), '{a: 1}');
  assert.equal((await c.send('setExpression', { expression: 'tom.name', value: '"Tim"', frameId: outer })).value, "'Tim'");

  stop = await c.go('next', stop);
  assert.deepEqual([stop.reason, stop.place], ['step', 'sum app.js:10']);
  stop = await c.go('stepOut', stop);
  assert.equal(stop.top.source.name, 'app.js');
  await c.breakpoints(app, [18]);
  await c.send('continue', { threadId: stop.threadId });
  stop = await c.stop();
  const long = await c.send('evaluate', { expression: 'long', frameId: stop.frameId });
  assert.deepEqual([long.indexedVariables, long.result.slice(0, 16)], [250, '(250) [0, 1, 2, ']);
  assert.deepEqual(await c.inside(long.variablesReference, { filter: 'indexed', start: 200, count: 2 }), { 200: '200', 201: '201' });
  assert.deepEqual(Object.keys(await c.inside(long.variablesReference, { filter: 'named' })), ['length', '[[Prototype]]']);

  // One of several calls in a line.
  const { targets } = await c.send('stepInTargets', { frameId: stop.frameId });
  assert.deepEqual(targets.map(({ label }) => label), ['log(…)', 'speak(…)', 'speak(…)']);
  await c.send('stepIn', { threadId: stop.threadId, targetId: 2 });
  stop = await c.stop();
  assert.deepEqual([stop.top.name, await c.value('times', stop.frameId)], ['Animal.speak', '2']);
  await c.send('restartFrame', { frameId: stop.frameId });
  stop = await c.stop();
  assert.deepEqual([stop.reason, stop.top.name], ['restart', 'Animal.speak']);
  await c.send('continue', { threadId: stop.threadId });
  assert.equal((await c.next('exited')).exitCode, 3);
  await c.next('terminated');
  assert.match(c.output, /n is 1, \{x\}\nn is 2, \{x\}\n[\s\S]*hello world \{a: 1, list: Array\(3\)\}\nTimTimTim 250\nProcess exited with code 3\n$/);
  const said = c.events.find(({ event, body }) => event === 'output' && body.output.startsWith('hello')).body;
  assert.deepEqual([said.source.name, said.line, said.category, said.variablesReference > 0], ['app.js', 16, 'stdout', true]);
});

test('breakpoints with counts, and breakpoints that come and go while it runs', async t => {
  const { dir, at } = files(t, { 'app.js': `let n = 0;
setInterval(() => {
  n++;
  debugger;
}, 1);
` });
  const c = new Client(t), app = at('app.js');
  await c.start({ request: 'launch', program: app, cwd: dir }, { breakpoints: { [app]: [{ line: 3, hitCondition: '3' }, { line: 5, hitCondition: 'often' }] } });
  let stop = await c.stop();
  assert.deepEqual([stop.description, await c.value('n', stop.frameId)], ['Paused on debugger statement', '1']);
  const [first, wrong] = await c.breakpoints(app, [{ line: 3, hitCondition: '> 2' }, { line: 5, hitCondition: 'often' }]);
  assert.equal(first.verified, true);
  assert.match(wrong.message, /Invalid hit condition "often"/);
  assert.deepEqual((await c.send('breakpointLocations', { source: { path: app }, line: 3 })).breakpoints, [{ line: 3, column: 3 }]);
  const seen = [];
  while (seen.length < 5) {
    await c.send('continue', { threadId: stop.threadId });
    stop = await c.stop();
    seen.push(stop.reason === 'breakpoint' ? 'b' + await c.value('n', stop.frameId) : 'd');
  }
  assert.deepEqual(seen, ['d', 'd', 'b3', 'd', 'b4']);
  await c.breakpoints(app, []);
  await c.send('continue', { threadId: stop.threadId });
  assert.equal((await c.stop()).description, 'Paused on debugger statement');
  await c.send('evaluate', { expression: 'clearInterval', context: 'watch' });
  await c.send('disconnect', {});
  await c.next('terminated');
});

test('TypeScript with source maps shows its own files', async t => {
  const { dir, at } = files(t, { 'src/math.ts': `interface Pair { a: number; b: number }

export function sum(pair: Pair): number {
  const { a, b } = pair;
  return a + b;
}
`, 'src/app.ts': `import { sum } from './math';

type Unused = string;
async function main(): Promise<void> {
  await null;
  const result = sum({ a: 1, b: 2 });
  console.log('result', result);
  throw new TypeError('no good');
}
void main();
` });
  for (const name of ['app', 'math']) {
    const { outputFiles } = buildSync({ entryPoints: [at(`src/${name}.ts`)], format: 'cjs', target: 'es2017', sourcemap: true, outfile: at(`out/${name}.js`), write: false });
    for (const { path, contents } of outputFiles) {
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, contents);
    }
  }
  const c = new Client(t), app = at('src/app.ts'), math = at('src/math.ts');
  await c.start({ request: 'launch', program: app, cwd: dir, outFiles: [dir + '/out/**/*.js'] }, { breakpoints: { [math]: [4], [app]: [3] }, filters: ['uncaught'] });
  let stop = await c.stop();
  // A line without code leads to the next one.
  assert.equal(stop.place, 'main app.ts:5');
  stop = await c.go('continue', stop);
  assert.deepEqual([stop.place, same(stop.top.source.path)], ['sum math.ts:4', same(math)]);
  assert.deepEqual(stop.frames.map(({ name, presentationHint }) => presentationHint === 'label' ? name : '').filter(Boolean).slice(0, 1), ['await']);
  assert.equal(stop.frames[1].line, 6);
  // A step leads to no helper that a tool has added.
  stop = await c.go('next', stop);
  assert.equal(stop.place, 'sum math.ts:5');
  stop = await c.go('stepOut', stop);
  assert.equal(stop.top.source.name, 'app.ts');
  await c.send('continue', { threadId: stop.threadId });
  stop = await c.stop();
  assert.deepEqual([stop.reason, stop.top.source.name, stop.top.line], ['exception', 'app.ts', 8]);
  assert.match(stop.text, /^TypeError: no good\n {4}at .*src.app\.ts:8:9/);
  const info = await c.send('exceptionInfo', { threadId: stop.threadId });
  assert.deepEqual([info.exceptionId, info.description, info.breakMode], ['TypeError', 'TypeError: no good', 'unhandled']);
  await c.send('continue', { threadId: stop.threadId });
  await c.next('terminated');
  assert.match(c.output, /result 3\nUncaught TypeError: no good\n[\s\S]*app\.ts:8:9[\s\S]*code 1\n$/);
  const { sources } = await c.send('loadedSources');
  assert.deepEqual(sources, []);
});

test('one bundle of several modules, with a map inside', async t => {
  const { dir, at } = files(t, { 'src/lib.ts': 'export const twice = (n: number) => {\n  return n * 2;\n};\n', 'src/index.ts': "import { twice } from './lib';\nconsole.log(twice(4));\n" });
  buildSync({ entryPoints: [at('src/index.ts')], bundle: true, minify: true, format: 'esm', platform: 'node', sourcemap: 'inline', outfile: at('dist/index.mjs') });
  const c = new Client(t);
  await c.start({ request: 'launch', program: at('dist/index.mjs'), cwd: dir }, { breakpoints: { [at('src/lib.ts')]: [2] } });
  const stop = await c.stop();
  assert.deepEqual([stop.top.source.name, stop.top.line, stop.frames[1].source.name], ['lib.ts', 2, 'index.ts']);
  await c.send('continue', { threadId: stop.threadId });
  await c.next('terminated');
  assert.match(c.output, /^8$/m);
});

test('a program with an idle worker ends', async t => {
  const { dir, at } = files(t, { 'app.js': `const { Worker } = require('node:worker_threads');
new Worker('require("node:worker_threads").parentPort.on("message", () => {})', { eval: true }).unref();
setTimeout(() => console.log('done'), 200);
` });
  const c = new Client(t);
  await c.start({ request: 'launch', program: at('app.js'), cwd: dir });
  await c.next('terminated');
  assert.match(c.output, /done/);
});

test('files that a tool compiles in memory, and a tool that is a batch file', async t => {
  const { dir, at } = files(t, { 'app.ts': `type Point = { x: number };


const make = (x: number): Point => ({ x });
console.log(make(3).x, process.argv.slice(2));
`, 'hook.js': `const { transformSync } = require(${JSON.stringify(require.resolve('esbuild'))});
const { readFileSync } = require('node:fs');
require.extensions['.ts'] = (module, file) => module._compile(transformSync(readFileSync(file, 'utf8'), { loader: 'ts', format: 'cjs', sourcemap: 'inline', sourcefile: file }).code, file);
`, 'the tools/run it.cmd': '@echo off\r\nnode -r ./hook.js %*\r\n', 'the tools/run it': '#!/bin/sh\nexec node -r ./hook.js "$@"\n' });
  chmodSync(at('the tools/run it'), 0o755);
  const c = new Client(t), app = at('app.ts');
  await c.start({ request: 'launch', runtimeExecutable: at('the tools/run it'), program: app, args: ['a b', '50%', 'x&y', '"q"'], cwd: dir }, { breakpoints: { [app]: [4, 5] } });
  let stop = await c.stop();
  assert.deepEqual([stop.reason, stop.top.source.name, stop.top.line], ['breakpoint', 'app.ts', 4]);
  stop = await c.go('continue', stop);
  assert.equal(stop.top.line, 5);
  assert.equal(await c.value('process.argv.slice(2).join()', stop.frameId), `'a b,50%,x&y,"q"'`);
  await c.send('continue', { threadId: stop.threadId });
  await c.next('terminated');
  assert.match(c.output, /^3 \(4\) /m);
});

test('exceptions with conditions, and those that somebody catches', async t => {
  const { dir, at } = files(t, { 'app.mjs': `for (const name of ['one', 'two', 'three']) {
  try { throw Object.assign(new Error(name), { name }); } catch { /* fine */ }
}
setTimeout(async () => { throw new RangeError('lost'); });
` });
  const c = new Client(t);
  await c.start({ request: 'launch', program: at('app.mjs'), cwd: dir }, { filterOptions: [{ filterId: 'all', condition: 'error.name === "two" || error.name === "RangeError"' }] });
  let stop = await c.stop();
  assert.deepEqual([stop.reason, stop.top.line, stop.text.split('\n')[0]], ['exception', 2, 'two: two']);
  await c.send('setExceptionBreakpoints', { filters: ['uncaught'] });
  stop = await c.go('continue', stop);
  assert.deepEqual([stop.reason, stop.text.split('\n')[0]], ['exception', 'RangeError: lost']);
  await c.send('disconnect', {});
});

test('workers and child processes are threads', async t => {
  const { dir, at } = files(t, {
    'app.js': `const { Worker } = require('node:worker_threads');
const { fork } = require('node:child_process');
new Worker(__dirname + '/worker.js', { workerData: 5 }).on('exit', () => {
  fork(__dirname + '/child.js', ['x']).on('exit', code => console.log('child ended', code));
});
`,
    'worker.js': `const { workerData } = require('node:worker_threads');
const twice = workerData * 2;
console.log('worker', twice);
`,
    'child.js': `const args = process.argv.slice(2);
console.log('child', args);
` });
  const c = new Client(t);
  await c.start({ request: 'launch', program: at('app.js'), cwd: dir }, { breakpoints: { [at('worker.js')]: [3], [at('child.js')]: [2] } });
  let stop = await c.stop();
  assert.deepEqual([stop.top.source.name, stop.top.line, await c.value('twice', stop.frameId)], ['worker.js', 3, '10']);
  let { threads } = await c.send('threads');
  assert.equal(threads.length, 2);
  assert.match(threads[0].name, /^app\.js \[\d+]$/);
  assert.match(threads[1].name, /worker\.js$/);
  await c.send('continue', { threadId: stop.threadId });
  stop = await c.stop();
  assert.deepEqual([stop.top.source.name, await c.value('args[0]', stop.frameId)], ['child.js', "'x'"]);
  ({ threads } = await c.send('threads'));
  assert.deepEqual(threads.map(({ name }) => name.replace(/ .*/, '')), ['app.js', 'child.js']);
  await c.send('continue', { threadId: stop.threadId });
  await c.next('terminated');
  assert.match(c.output, /worker 10\nchild \(1\) \['x'\]\nchild ended 0\n/);
});

test('stopping at the start, pausing, restarting and ending', async t => {
  const { dir, at } = files(t, { 'app.js': `// First comes a comment.
let n = 0;
console.log('begins');
setInterval(() => { n++; }, 5);
` });
  const c = new Client(t);
  await c.start({ request: 'launch', program: at('app'), cwd: dir, stopOnEntry: true });
  let stop = await c.stop();
  assert.deepEqual([stop.reason, stop.top.line, c.output.includes('begins')], ['entry', 2, false]);
  await c.send('continue', { threadId: stop.threadId });
  await c.says('begins');
  await c.send('pause', { threadId: stop.threadId });
  stop = await c.stop();
  assert.equal(stop.reason, 'pause');
  await assert.rejects(c.send('scopes', { frameId: 1 }), /went on/);
  await c.send('restart', {});
  stop = await c.stop();
  assert.equal(stop.reason, 'entry');
  assert.equal(c.events.some(({ event }) => event === 'terminated'), false);
  await c.send('terminate', {});
  await c.next('terminated');
});

test('the window of an extension loads again, and ends when it is told to', async t => {
  // What the app does for the debugger, without a window.
  const { dir, at } = files(t, { 'app.js': `const { spawn } = require('node:child_process');
let host;
function start() {
  const inspected = process.argv.includes('--inspect-brk-extensions=0');
  const child = host = spawn(process.execPath, [...inspected ? ['--inspect-brk=127.0.0.1:0'] : [], __dirname + '/work/extension.js'], { stdio: ['pipe', 'inherit', 'pipe'] });
  child.stderr.setEncoding('utf8').on('data', text => process.stdout.write(text.replace(/^For help.*\\n/m, '')));
}
console.log(process.argv.slice(2).filter(arg => !arg.startsWith('--debugId=')).join(' '), process.env.CODE_GPUI_DATA_DIR, process.env.CODE_GPUI_OTHER, process.env.NODE_OPTIONS);
start();
let asks = process.argv.includes('--asks');
require('node:readline').createInterface(process.stdin).on('line', word => {
  console.log('told to ' + word);
  if (word === 'close' && asks) return;
  const old = host;
  host.stdin.end();
  if (word === 'reload') old.on('exit', start);
  else old.on('exit', () => process.exit(0));
});
`, 'work/extension.js': `let visits = 0;
function visit() {
  visits++;
}
visit();
console.log('started', visits);
process.stdin.resume().on('end', () => process.exit());
` });
  const before = { CODE_GPUI_DATA_DIR: process.env.CODE_GPUI_DATA_DIR, CODE_GPUI_OTHER: process.env.CODE_GPUI_OTHER, NODE_OPTIONS: process.env.NODE_OPTIONS };
  Object.assign(process.env, { CODE_GPUI_DATA_DIR: 'data', CODE_GPUI_OTHER: 'other' });
  delete process.env.NODE_OPTIONS;
  t.after(() => { for (const [name, value] of Object.entries(before)) value === undefined ? delete process.env[name] : process.env[name] = value; });
  const config = { type: 'extensionHost', request: 'launch', cwd: dir, runtimeExecutable: process.execPath, runtimeArgs: [at('app.js')],
    args: ['--extensionDevelopmentPath=' + at('work')], autoAttachChildProcesses: false, continueOnAttach: true };
  let c = new Client(t);
  const breakpoints = { [at('work/extension.js')]: [3] };
  await c.start({ ...config, outputCapture: 'std' }, { breakpoints });
  let stop = await c.stop();
  assert.deepEqual([stop.reason, stop.place], ['breakpoint', 'visit extension.js:3']);
  assert.match((await c.send('threads')).threads[0].name, /^Extension Host/);
  assert.match(c.output, /^--inspect-brk-extensions=0 --extensionDevelopmentPath=\S+work data undefined undefined$/m);
  // A new start of the same configuration keeps the window.
  await c.send('restart', { arguments: { ...config } });
  stop = await c.stop();
  assert.equal(stop.place, 'visit extension.js:3');
  assert.equal(c.events.filter(({ event }) => event === 'terminated').length, 0);
  await c.send('continue', { threadId: stop.threadId });
  await c.says('started 1');
  assert.equal(c.output.match(/told to reload/g).length, 1);
  await c.send('terminate', {});
  assert.equal((await c.next('exited')).exitCode, 0);
  assert.match(c.output, /told to close/);

  // Other arguments need another window, and one that asks something ends the second time.
  c = new Client(t);
  await c.start({ ...config, outputCapture: 'std' }, { breakpoints });
  await c.stop();
  await c.send('restart', { arguments: { ...config, args: ['--asks'] } });
  stop = await c.stop();
  assert.match(c.output, /told to close\n[^]*^--inspect-brk-extensions=0 --asks data/m);
  await c.send('terminate', {});
  await c.until(() => c.output.match(/told to close/g).length > 1 || undefined);
  assert.equal(c.events.some(({ event }) => event === 'exited'), false);
  await c.send('terminate', {});
  await c.next('exited');

  // Without debugging nobody waits for a debugger.
  c = new Client(t);
  await c.start({ ...config, noDebug: true });
  await c.says('started 1');
  assert.match(c.output, /^--extensionDevelopmentPath=/m);
  await c.send('disconnect', { terminateDebuggee: true });
  await c.next('terminated');
});

test('tests of an extension that its test CLI names', async t => {
  const tests = [
    { config: { label: 'unit', launchArgs: ['--disable-extensions'] }, extensionDevelopmentPath: '/bird', extensionTestsPath: '/cli/runner.cjs', env: { TESTS: 'unit' } },
    { config: {}, extensionDevelopmentPath: ['/bird', '/egg'], extensionTestsPath: '/cli/runner.cjs', env: {} },
  ];
  const { at } = files(t, {
    'node_modules/@vscode/test-cli/out/bin.mjs': `import { basename } from 'node:path';
const [, , name, file, wish] = process.argv;
if (name !== '--config' || wish !== '--list-configuration') process.exit(2);
if (basename(file) === 'broken.mjs') throw new Error('no such thing');
console.log(basename(file) === 'none.mjs' ? '[]' : ${JSON.stringify(JSON.stringify(tests))});
`,
    'bird/.vscode-test.mjs': '', 'bird/broken.mjs': '', 'bird/none.mjs': '',
  });
  const config = { type: 'extensionHost', testConfiguration: at('bird/.vscode-test.mjs'), args: '--user-data-dir "my data"', env: { TESTS: 'all', MORE: '1' } };
  const never = () => assert.fail('Nobody has to choose');
  const unit = await withTests({ ...config, testConfigurationLabel: 'unit' }, never);
  assert.deepEqual(unit.args, ['--user-data-dir', 'my data', '--disable-extensions', '--extensionDevelopmentPath=/bird', '--extensionTestsPath=/cli/runner.cjs']);
  assert.deepEqual(unit.env, { TESTS: 'unit', MORE: '1' });
  const second = await withTests({ ...config, args: undefined }, all => {
    assert.deepEqual(all.map(({ label }) => label), ['unit', '#2']);
    return all[1];
  });
  assert.deepEqual(second.args, ['--extensionDevelopmentPath=/bird', '--extensionDevelopmentPath=/egg', '--extensionTestsPath=/cli/runner.cjs']);
  assert.equal(await withTests(config, () => undefined), undefined);
  await assert.rejects(withTests({ ...config, testConfigurationLabel: 'other' }, never), /Cannot find "other" in .*It has "unit", "#2"/);
  await assert.rejects(withTests({ ...config, testConfiguration: at('bird/broken.mjs') }, never), /Cannot read the tests in [^]*no such thing/);
  await assert.rejects(withTests({ ...config, testConfiguration: at('bird/none.mjs') }, never), /There are no tests/);
});

test('attaching to programs that run already', async t => {
  const { dir, at } = files(t, { 'app.js': `let n = 0;
setInterval(() => {
  n++;
}, 5);
` });
  const run = async (...args) => {
    const child = spawn(process.execPath, [...args, at('app.js')], { cwd: dir, stdio: ['ignore', 'ignore', 'pipe'] });
    t.after(() => child.kill());
    let said = '';
    child.stderr.setEncoding('utf8').on('data', text => { said += text; });
    while (args.length && !/ws:\/\/\S+/.test(said)) await once(child.stderr, 'data');
    return { child, url: /ws:\/\/\S+/.exec(said)?.[0] };
  };
  const { child, url } = await run('--inspect-brk=127.0.0.1:0');
  let c = new Client(t);
  await c.start({ request: 'attach', port: Number(new URL(url).port), address: '127.0.0.1' }, { breakpoints: { [at('app.js')]: [3] } });
  let stop = await c.stop();
  assert.deepEqual([stop.reason, stop.top.line], ['entry', 1]);
  stop = await c.go('continue', stop);
  assert.deepEqual([stop.reason, stop.top.line], ['breakpoint', 3]);
  // The program goes on without the debugger.
  await c.send('disconnect', {});
  await c.next('terminated');
  assert.equal(child.exitCode, null);
  c = new Client(t);
  await c.start({ request: 'attach', websocketAddress: url });
  assert.ok(Number(await c.value('process.uptime()')) > 0);
  child.kill();
  await c.next('terminated');

  c = new Client(t);
  await assert.rejects(c.start({ request: 'attach', port: 1, timeout: 100 }), /Could not connect to debug target at http:\/\/localhost:1/);
  await c.next('terminated');
});

test('connecting again after a program has come back', async t => {
  const { dir, at } = files(t, { 'app.js': 'setInterval(() => {}, 1000);\n' });
  const server = createServer().listen(0, '127.0.0.1');
  await once(server, 'listening');
  const { port } = server.address();
  server.close();
  await once(server, 'close');
  const run = () => {
    const child = spawn(process.execPath, [`--inspect=127.0.0.1:${port}`, at('app.js')], { cwd: dir, stdio: 'ignore' });
    t.after(() => child.kill());
    return child;
  };
  const first = run(), c = new Client(t);
  await c.start({ request: 'attach', port, address: '127.0.0.1', restart: { delay: 20 } });
  assert.equal((await c.next('thread')).reason, 'started');
  first.kill();
  assert.equal((await c.next('thread')).reason, 'exited');
  run();
  assert.equal((await c.next('thread')).reason, 'started');
  await c.send('disconnect', { terminateDebuggee: true });
  await c.next('terminated');
});

test('the console: groups, tables, errors, colors and what a program writes itself', async t => {
  const { dir, at } = files(t, { 'app.js': `console.group('outer');
console.info('inner');
console.groupEnd();
console.table([{ a: 1, b: 'x' }, { a: 2 }]);
console.error(new Error('bad'));
console.warn('careful');
console.assert(1 === 2, 'numbers differ');
console.log('%cred', 'color: red; font-weight: bold');
console.trace('here');
console.log(new Map([['k', { v: 1 }]]), new Set([1]), [undefined, null, 10n, Symbol('s')], () => 1, /x/g, -0);
process.stdout.write('direct\\n');
` });
  let c = new Client(t);
  await c.start({ request: 'launch', program: at('app.js'), cwd: dir });
  await c.next('terminated');
  const said = c.events.filter(({ event }) => event === 'output').map(({ body }) => body).slice(1);
  assert.deepEqual(said.slice(0, 3).map(({ output, group }) => [output, group]), [['outer\n', 'start'], ['inner\n', undefined], ['', 'end']]);
  assert.equal(said[3].output, '┌─────────┬───┬─────┐\n│ (index) │ a │ b   │\n├─────────┼───┼─────┤\n│ 0       │ 1 │ \'x\' │\n│ 1       │ 2 │     │\n└─────────┴───┴─────┘\n');
  assert.match(said[4].output, /^Error: bad\n {4}at /);
  assert.deepEqual(said.slice(4, 7).map(({ category }) => category), ['stderr', 'stderr', 'stderr']);
  assert.equal(said[6].output, 'Assertion failed: numbers differ\n');
  assert.equal(said[7].output, '\x1b[0;31;1mred\x1b[0m\n');
  assert.match(said[8].output, /^Trace: here\n {4}at <anonymous> \(.*app\.js:9:9\)/);
  assert.equal(said[9].output, "Map(1) {'k' => {v: 1}} Set(1) {1} (4) [undefined, null, 10n, Symbol(s)] ƒ () /x/g -0\n");
  assert.equal(c.output.includes('direct'), false);
  c = new Client(t);
  await c.start({ request: 'launch', program: at('app.js'), cwd: dir, outputCapture: 'std' });
  await c.next('terminated');
  assert.match(c.output, /inner\n[\s\S]*direct\n/);
  assert.doesNotMatch(c.output, /Debugger|inspector/);
});

test('a program in a terminal, and its variables', async t => {
  const { dir, at } = files(t, { 'app.js': 'console.log(process.env.FROM_FILE, process.env.OWN, process.argv.slice(2));\n', '.env': 'FROM_FILE="a b"\nOWN=file\n' });
  const c = new Client(t);
  c.onRequest = ({ seq, command, arguments: { args, env, cwd, kind, title } }) => {
    assert.deepEqual([command, kind, title, env.OWN], ['runInTerminal', 'integrated', 'My app', 'config']);
    const child = spawn(args[0], args.slice(1), { cwd, env: { ...process.env, ...env }, stdio: 'ignore' });
    t.after(() => child.kill());
    void c.debug.receive({ type: 'response', request_seq: seq, command, success: true, body: { processId: child.pid } });
  };
  await c.start({ request: 'launch', name: 'My app', program: at('app.js'), args: ['one', 'two words'], cwd: dir, console: 'integratedTerminal', envFile: at('.env'), env: { OWN: 'config' } }, { breakpoints: { [at('app.js')]: [1] } });
  const stop = await c.stop();
  assert.equal(await c.value('process.env.FROM_FILE + process.env.OWN + process.argv.slice(2)', stop.frameId), "'a bconfigone,two words'");
  await c.send('continue', { threadId: stop.threadId });
  await c.next('terminated');
});

test('without debugging, and what is said when it does not start', async t => {
  const { dir, at } = files(t, { 'app.js': 'debugger;\nconsole.log("runs", process.env.NODE_OPTIONS);\n', 'broken.mjs': 'import "./missing.mjs";\n' });
  let c = new Client(t);
  await c.start({ request: 'launch', program: at('app.js'), cwd: dir, noDebug: true });
  await c.next('terminated');
  assert.match(c.output, new RegExp('^runs ' + process.env.NODE_OPTIONS + '$', 'm'));
  c = new Client(t);
  await assert.rejects(c.start({ request: 'launch', program: at('none.js'), cwd: dir }), /Cannot find the program .*none\.js/);
  c = new Client(t);
  await assert.rejects(c.start({ request: 'launch', program: at('app.js'), cwd: dir, runtimeExecutable: 'no-such-runtime' }), /Can't find Node\.js binary "no-such-runtime"/);
  c = new Client(t);
  await c.start({ request: 'launch', program: at('broken.mjs'), cwd: dir });
  await c.next('terminated');
  assert.match(c.output, /ERR_MODULE_NOT_FOUND|Cannot find module/);
});

test('files that somebody wants to skip', async t => {
  const { dir, at } = files(t, { 'app.js': `const { each } = require('./lib/each');
each([1], n => {
  console.log(n);
});
`, 'lib/each.js': `exports.each = (list, run) => {
  for (const item of list) {
    run(item);
  }
};
` });
  const c = new Client(t);
  await c.start({ request: 'launch', program: at('app.js'), cwd: dir, skipFiles: ['<node_internals>/**', dir + '/lib/**'] }, { breakpoints: { [at('app.js')]: [2] } });
  let stop = await c.stop();
  stop = await c.go('stepIn', stop);
  assert.equal(stop.top.source.name + ':' + stop.top.line, 'app.js:3');
  assert.equal(stop.frames[1].source.presentationHint, 'deemphasize');
  await c.send('toggleSkipFileStatus', { resource: at('lib/each.js') });
  stop = await c.stop();
  assert.equal(stop.frames[1].source.presentationHint, undefined);
  await c.send('disconnect', {});
});

test('names that can follow a text', async t => {
  const { dir, at } = files(t, { 'app.js': `const tree = { leaf: { green: true, 'dark side': 1 } }, rows = [tree];
debugger;
` });
  const c = new Client(t);
  await c.start({ request: 'launch', program: at('app.js'), cwd: dir });
  const { frameId } = await c.stop();
  const names = async text => (await c.send('completions', { frameId, text, column: text.length + 1 })).targets;
  assert.deepEqual((await names('tree.leaf.gr'))[0], { label: 'green', type: 'property', start: 10, length: 2, sortText: '0000000' });
  assert.ok((await names('if (rows[0].leaf.')).every(({ label }) => label !== 'dark side'));
  assert.deepEqual((await names('tree.leaf["da')).slice(0, 2).map(({ label, start, length }) => [label, start, length]), [['["green"]', 9, 4], ['["dark side"]', 9, 4]]);
  assert.ok((await names('"abc".to')).some(({ label }) => label === 'toUpperCase'));
  const all = await names('tr');
  for (const label of ['tree', 'rows', 'require', 'process', 'typeof']) assert.ok(all.some(row => row.label === label), label);
  assert.deepEqual(await names('nothing.here.'), []);
  await c.send('disconnect', {});
  assert.deepEqual(['a.b[0].c', 'x = f(1, ")").g', 'new Set([1])', 'a + (b.c)', '"text"', 'a?.b', '1 +'].map(ownerBefore), ['a.b[0].c', 'f(1, ")").g', 'Set([1])', '(b.c)', '"text"', 'a?.b', undefined]);
});

test('programs that tools start tell the debugger where they are', async t => {
  const { dir, at } = files(t, { 'app.js': 'console.log("went on");\n', 'node_modules/npm/bin/npm-cli.js': 'require("node:child_process").spawnSync(process.execPath, ["app.js"], { stdio: "inherit" });\n' });
  const found = [], passed = [];
  const server = await listenFor(newAddress(), about => { found.push(about); }, about => passed.push(about));
  t.after(() => server.close());
  const run = async (file, more) => {
    const child = spawn(process.execPath, [file], { cwd: dir, env: { ...process.env, ...variables(server.address, more) } });
    let text = '';
    child.stdout.on('data', data => { text += data; });
    await once(child, 'close');
    assert.equal(text, 'went on\n');
    return child.pid;
  };
  const npm = await run('node_modules/npm/bin/npm-cli.js', { follow: true });
  assert.deepEqual(passed, [{ pid: npm, passes: true }]);
  assert.deepEqual(found.map(({ script, ppid, cwd }) => [same(script), ppid, same(cwd)]), [[same(at('app.js')), npm, same(dir)]]);
  const smart = { filter: 'smart', tools: { known: ['mocha'], patterns: [[false, '.*'], [true, '.*/node_modules/.*']] } };
  await run('app.js', smart);
  await run('app.js', { filter: 'onlyWithFlag' });
  assert.equal(found.length, 2);
});

test('source maps, patterns, words and messages', t => {
  const { code, map } = transformSync('const a: number = 1;\n\nconsole.log(\n  a);\n', { loader: 'ts', sourcemap: 'external', sourcefile: 'a.ts' });
  const one = new SourceMap(JSON.parse(map));
  assert.equal(code.split('\n')[1], 'console.log(');
  assert.deepEqual([one.original(1, 0), one.original(2, 2)].map(({ line, column }) => [line, column]), [[2, 0], [3, 2]]);
  // A line without code leads to the next one.
  assert.deepEqual(one.generated(0, 1), [{ line: 1, column: 0 }]);
  const both = new SourceMap({ version: 3, sections: [{ offset: { line: 0, column: 0 }, map: JSON.parse(map) }, { offset: { line: 10, column: 0 }, map: { ...JSON.parse(map), sources: ['b.ts'], sourceRoot: 'src' } }] });
  assert.deepEqual([both.sources.map(({ name }) => name), both.original(11, 0)], [['a.ts', 'src/b.ts'], { source: 1, line: 2, column: 0 }]);
  assert.equal(new SourceMap({ version: 3, sources: ['a'], mappings: 'AAAA;!!' }).rows.length, 1);

  const fits = matcher(['**', '!**/node_modules/**', '**/node_modules/mine/*.{js,ts}']);
  assert.deepEqual(['C:\\a\\b.js', '/x/node_modules/y/z.js', '/x/node_modules/mine/a.ts'].map(fits), [true, false, true]);
  assert.equal(matcher(['/p/**/*.(m|c|)js'])('/p/q/r.mjs'), true);
  assert.deepEqual(words('one "two words" --a=\'b c\' "\\"q\\""'), ['one', 'two words', '--a=b c', '"q"']);
  assert.equal(logCode('100% of {a}'), 'console.log("100%% of %s", (() => { try { return (a) } catch (e) { return e } })())');
  assert.equal(format([{ type: 'string', value: '%d%% of %s %o' }, { type: 'string', value: '12' }, { type: 'number', value: 3 }]), '12% of 3 %o');
  const { at } = files(t, { '.env': '# no\nA=1 # one\nexport B = "x\\ny"\nC=\'$A\'\n\nD=' });
  assert.deepEqual(readEnvironment(at('.env')), { A: '1', B: 'x\ny', C: '$A', D: '' });
  assert.throws(() => readEnvironment(at('none')), /doesn't exist/);
});
