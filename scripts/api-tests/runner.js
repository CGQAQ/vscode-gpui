// The part of Mocha that VS Code's API tests use. It runs inside the extension
// host and writes one line of JSON for each test.
const { begin, lost, tell } = require('./tell.js');
// Only inside of the app.
const vscode = (() => { try { return require('vscode'); } catch { return undefined; } })();

class Suite {
  tests = []; suites = []; hooks = { before: [], after: [], each: [], eachAfter: [] };
  constructor(name, parent, skipped = false) {
    Object.assign(this, { name, parent, skipped, retries: parent?.retries ?? 0, time: parent?.time ?? 20000 });
  }
}
class Skip extends Error { }
exports.Skip = Skip;

const root = new Suite('');
let now = root;
function suite(name, define, skipped = false) {
  const own = new Suite(name, now, skipped || now.skipped), outer = now;
  outer.suites.push(own);
  const self = {
    timeout(ms) { own.time = Math.max(ms, 1); return self; },
    retries(count) { own.retries = count; return self; },
    slow: () => self,
  };
  now = own;
  try { define.call(self); } finally { now = outer; }
}
suite.skip = (name, define) => suite(name, define ?? (() => { }), true);
function test(name, fn) { now.tests.push({ name, fn, skipped: !fn || now.skipped }); }
test.skip = (name, fn) => { now.tests.push({ name, fn, skipped: true }); };
const hook = kind => fn => { now.hooks[kind].push(fn); };
Object.assign(globalThis, {
  suite, describe: suite, test, it: test,
  suiteSetup: hook('before'), before: hook('before'), suiteTeardown: hook('after'), after: hook('after'),
  setup: hook('each'), beforeEach: hook('each'), teardown: hook('eachAfter'), afterEach: hook('eachAfter'),
});

// Some tests replace the timers.
const { setTimeout, clearTimeout } = globalThis;
const call = (fn, time, title) => new Promise((done, fail) => {
  let timer;
  const arm = ms => {
    clearTimeout(timer);
    if (ms) timer = setTimeout(() => fail(new Error('No end after ' + ms + ' ms')), Math.min(ms, Math.max(root.time, 30000)));
  };
  const about = { title, fullTitle: () => title };
  const self = {
    timeout(ms) { arm(ms); return self; }, skip() { throw new Skip(); }, retries: () => self, slow: () => self,
    test: about, currentTest: about,
  };
  const end = error => { clearTimeout(timer); error ? fail(error) : done(); };
  arm(time);
  try {
    if (fn.length) fn.call(self, end);
    else Promise.resolve(fn.call(self)).then(() => end(), end);
  } catch (error) { end(error); }
});

const words = error => (error instanceof Error ? error.stack : JSON.stringify(error)) ?? String(error);

async function run(own, titles, only) {
  const name = title => [...titles, title].join(' > ');
  const wanted = (suite, titles) => suite.tests.some(test => only.test([...titles, test.name].join(' > ')))
    || suite.suites.some(inner => wanted(inner, [...titles, inner.name]));
  if (!wanted(own, titles)) return;
  async function around(kind, title) {
    for (const fn of own.hooks[kind]) {
      try { await call(fn, root.time, title); } catch (error) {
        if (error instanceof Skip) return true;
        tell({ test: name(title), result: 'fail', error: words(error) });
      }
    }
  }
  const skipped = own.skipped || await around('before', '(before all)');
  const chain = [];
  for (let at = own; at; at = at.parent) chain.unshift(at);
  for (const test of own.tests) {
    const title = name(test.name);
    if (!only.test(title)) continue;
    if (skipped || test.skipped) { tell({ test: title, result: 'skip' }); continue; }
    begin(title);
    const began = Date.now();
    let error, result;
    for (let trial = 0; trial <= own.retries && result !== 'pass' && result !== 'skip'; trial++) {
      [error, result] = [undefined, 'pass'];
      try {
        for (const suite of chain) for (const fn of suite.hooks.each) await call(fn, root.time, test.name);
        await call(test.fn, own.time, test.name);
      } catch (e) {
        [error, result] = e instanceof Skip ? [undefined, 'skip'] : [e, 'fail'];
      }
      for (const suite of chain.toReversed()) for (const fn of suite.hooks.eachAfter) {
        try { await call(fn, root.time, test.name); } catch (e) {
          if (result === 'pass') [error, result] = [e, 'fail'];
        }
      }
    }
    tell({ test: title, result, ms: Date.now() - began, error: error && words(error) });
  }
  for (const inner of own.suites) await run(inner, [...titles, inner.name], only);
  if (!own.skipped) await around('after', '(after all)');
}

function commands() {
  // VS Code has these for its own tests only.
  let level = 'info';
  const { registerCommand } = vscode.commands;
  registerCommand('_extensionTests.getLogLevel', () => level);
  registerCommand('_extensionTests.setLogLevel', value => { level = value; });
  registerCommand('_workbench.revertAllDirty', async () => {
    const revert = async show => {
      await show();
      await vscode.commands.executeCommand('workbench.action.files.revert');
    };
    for (const doc of vscode.workspace.textDocuments) {
      if (doc.isDirty && doc.uri.scheme !== 'vscode-notebook-cell') await revert(() => vscode.window.showTextDocument(doc));
    }
    for (const book of vscode.workspace.notebookDocuments) {
      if (book.isDirty) await revert(() => vscode.window.showNotebookDocument(book));
    }
  });
}

/** A test may give no words at all, which newer versions of Node.js refuse. */
function forgive(assert) {
  for (const [name, check] of Object.entries(assert)) {
    if (/equal$/i.test(name)) assert[name] = (...args) => check(...args[2] === undefined ? args.slice(0, 2) : args);
  }
}
for (const assert of [require('node:assert'), require('node:assert').strict]) forgive(assert);

exports.start = (context, files, { tests, seconds }) => {
  if (seconds) root.time = seconds * 1000;
  globalThis.testExtensionContext = context;
  lost(error => tell({ lost: words(error) }));
  if (vscode?.commands) commands();
  for (const [name, load] of files) suite(name, load);
  // Let the window settle first.
  setTimeout(async () => {
    await run(root, [], new RegExp(tests));
    tell({ end: true });
  }, vscode?.commands ? 4000 : 0);
};
