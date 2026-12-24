// The part of Sinon that VS Code's tests use.
const undo = [];
let timers;

function spy(run) {
  const fake = function (...args) {
    const call = { args, thisValue: this };
    fake.calls.push(call);
    try { return call.returnValue = run.apply(this, args); } catch (error) { call.exception = error; throw error; }
  };
  const act = (name, does) => { fake[name] = (...args) => { run = does(...args); return fake; }; };
  act('returns', value => () => value);
  act('resolves', value => () => Promise.resolve(value));
  act('rejects', error => () => Promise.reject(error));
  act('throws', error => () => { throw error; });
  act('callsFake', does => does);
  Object.defineProperties(fake, {
    callCount: { get: () => fake.calls.length },
    called: { get: () => fake.calls.length > 0 },
    calledOnce: { get: () => fake.calls.length === 1 },
    firstCall: { get: () => fake.calls[0] ?? null },
    lastCall: { get: () => fake.calls.at(-1) ?? null },
    args: { get: () => fake.calls.map(call => call.args) },
  });
  return Object.assign(fake, {
    calls: [], getCalls: () => [...fake.calls], getCall: at => fake.calls[at] ?? null,
    resetHistory: () => { fake.calls = []; },
  });
}

function stub(target, name, run) {
  if (!target) return spy(() => { });
  const found = Object.getOwnPropertyDescriptor(target, name);
  if (!(name in target)) throw new TypeError(`There is no ${String(name)} to replace`);
  const restore = () => { found ? Object.defineProperty(target, name, found) : delete target[name]; };
  const set = value => {
    Object.defineProperty(target, name, { configurable: true, enumerable: found?.enumerable ?? true, writable: true, value });
  };
  const fake = spy(run ?? (() => { })), wrappedMethod = target[name];
  if (typeof wrappedMethod === 'function') set(fake);
  undo.push(restore);
  return Object.assign(fake, {
    restore, wrappedMethod, value(value) { set(value); return fake; },
    get(get) { Object.defineProperty(target, name, { configurable: true, enumerable: true, get }); return fake; },
  });
}

module.exports = {
  stub, fake: run => spy(run ?? (() => { })),
  spy(target, name) {
    if (!target) return spy(() => { });
    const was = target[name];
    return stub(target, name, function (...args) { return was.apply(this, args); });
  },
  useFakeTimers({ toFake } = {}) {
    const { mock } = require('node:test');
    const apis = ['setTimeout', 'setInterval', 'Date'];
    mock.timers.enable({ apis: toFake ? apis.filter(name => toFake.includes(name)) : apis });
    timers = mock.timers;
    return { tick: ms => timers.tick(ms), restore: () => timers.reset() };
  },
  restore() {
    while (undo.length) undo.pop()();
    timers?.reset();
    timers = undefined;
  },
};
