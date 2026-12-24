// Which of the tests of a file are at the cursor.

const isIn = (group, id) => id.startsWith(group + '\0');
const compare = (a, b) => a[0] - b[0] || a[1] - b[1];
const start = range => [range.startLineNumber, range.startColumn];
const end = range => [range.endLineNumber, range.endColumn];
const same = (a, b) => !compare(start(a), start(b)) && !compare(end(a), end(b));

/**
 * The tests with the smallest range around the cursor, or the next ones above
 * it. A group comes before its tests.
 */
export function testsAt(tests, line, column) {
  const at = [line, column];
  let around = { tests: [] }, before = { tests: [] };
  const add = (best, test) => {
    if (!best.range || !same(best.range, test.range)) return { range: test.range, tests: [test] };
    if (!best.tests.some(({ extId }) => isIn(extId, test.extId))) best.tests.push(test);
    return best;
  };
  for (const test of tests) {
    const { range } = test;
    if (!range) continue;
    if (compare(start(range), at) <= 0 && compare(at, end(range)) <= 0) around = add(around, test);
    else if (compare(start(range), at) < 0) {
      const { range: best } = before;
      if (!best || compare(start(best), start(range)) < 0 || same(best, range)) before = add(before, test);
    }
  }
  return around.tests.length ? around.tests : before.tests;
}

/** Without those that run with their group anyway. */
export const outermost = tests => tests.filter(({ extId }) => !tests.some(other => isIn(other.extId, extId)));
