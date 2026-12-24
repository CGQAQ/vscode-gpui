// A small mocha.
require('./browser.cjs');
const suites = [], tests = [];
const hooks = { setup: [], teardown: [], suiteSetup: [], suiteTeardown: [] };
let current = { title: '', parent: null, setup: [], teardown: [], suiteSetup: [], suiteTeardown: [] };
globalThis.suite = globalThis.describe = Object.assign((title, body) => {
  const own = { title, parent: current, setup: [], teardown: [], suiteSetup: [], suiteTeardown: [] };
  const before = current; current = own;
  try { body.call({ timeout() {} }); } finally { current = before; }
}, { skip() {}, only: (...a) => globalThis.suite(...a) });
globalThis.test = globalThis.it = Object.assign((title, body) => tests.push({ title, body, file: globalThis.testFile, suite: current }), { skip() {}, only: (...a) => globalThis.test(...a) });
for (const name of ['setup', 'teardown', 'suiteSetup', 'suiteTeardown']) globalThis[name] = body => current[name].push(body);
globalThis.beforeEach = globalThis.setup; globalThis.afterEach = globalThis.teardown;
globalThis.before = globalThis.suiteSetup; globalThis.after = globalThis.suiteTeardown;
const chain = suite => suite ? [...chain(suite.parent), suite] : [];
const context = { timeout() {}, skip() { throw new Error('skipped'); }, currentTest: {}, test: {} };
module.exports = async (bundle, around = (_, run) => run()) => {
  require(bundle);
  const failed = [], begun = new Set();
  for (const t of tests) {
    const all = chain(t.suite);
    const name = [...all.map(s => s.title), t.title].filter(Boolean).join(' - ');
    context.currentTest = context.test = { title: t.title, state: 'passed', fullTitle: () => name, isFailed: () => false };
    try {
      for (const s of all) if (!begun.has(s)) { begun.add(s); for (const f of s.suiteSetup) await call(f); }
      for (const s of all) for (const f of s.setup) await call(f);
      await around({ name, file: t.file }, () => call(t.body));
    } catch (error) { failed.push([t.file, name, error]); }
    for (const s of [...all].reverse()) for (const f of s.teardown) try { await call(f); } catch (error) { failed.push([t.file, name + ' (teardown)', error]); }
  }
  return { count: tests.length, failed };
};
const call = f => f.length ? new Promise((done, fail) => f.call(context, error => error ? fail(error) : done())) : f.call(context);
