// The little that the tests of the editor use.
const spyOf = (own = () => undefined) => {
  const f = function (...args) { f.calls.push(args); f.callCount++; f.called = true; f.calledOnce = f.callCount === 1; f.args = f.calls; return f.own.apply(this, args); };
  Object.assign(f, { calls: [], args: [], callCount: 0, called: false, calledOnce: false, own });
  f.returns = value => { f.own = () => value; return f; };
  f.callsFake = body => { f.own = body; return f; };
  f.throws = error => { f.own = () => { throw error; }; return f; };
  f.resolves = value => f.returns(Promise.resolve(value));
  f.resetHistory = f.reset = () => { f.calls = f.args = []; f.callCount = 0; f.called = f.calledOnce = false; };
  f.withArgs = () => f; f.onCall = f.onFirstCall = f.onSecondCall = () => f;
  f.getCall = n => ({ args: f.calls[n] });
  f.calledWith = (...a) => f.calls.some(c => a.every((x, i) => x === c[i]));
  return f;
};
const patch = (object, name, body) => {
  if (!object) return spyOf();
  const before = object[name], f = spyOf(body ?? (() => undefined));
  object[name] = f; f.restore = () => { object[name] = before; };
  return f;
};
const sinon = { spy: (o, n) => n === undefined ? spyOf(typeof o === 'function' ? o : undefined) : patch(o, n, o[n]), stub: patch, restore() {},
  match: Object.assign(x => x, { any: {} }), useFakeTimers: () => { throw new Error('No fake timers'); },
  createSandbox: () => sinon,
  createStubInstance: type => {
    const made = Object.create(type.prototype);
    for (let own = type.prototype; own && own !== Object.prototype; own = Object.getPrototypeOf(own))
      for (const [name, { value }] of Object.entries(Object.getOwnPropertyDescriptors(own))) if (typeof value === 'function' && name !== 'constructor') made[name] ??= spyOf();
    return made;
  } };
module.exports = Object.assign(sinon, { default: sinon });
