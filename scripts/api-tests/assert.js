// The part of node:assert that tests in a page use.
const isObject = value => value !== null && typeof value === 'object';
const same = (a, b) => !isObject(a) || !isObject(b) ? Object.is(a, b) : Array.isArray(a) === Array.isArray(b)
  && [...new Set([...Object.keys(a), ...Object.keys(b)])].every(key => key in a && key in b && same(a[key], b[key]));
function ok(value, words = 'Expected something true') {
  if (!value) throw words instanceof Error ? words : new Error(words);
}
module.exports = Object.assign((...args) => ok(...args), {
  ok,
  equal: (a, b, words = `${JSON.stringify(a)} is not ${JSON.stringify(b)}`) => ok(a == b, words),
  deepStrictEqual: (a, b, words = `${JSON.stringify(a)} is not ${JSON.stringify(b)}`) => ok(same(a, b), words),
});
module.exports.strict = module.exports;
