// Only invoked by the explicit, disposable native smoke probe.
const assert = require('node:assert/strict');
const { basename } = require('node:path');
assert.deepEqual(process.argv.slice(2), ['two words', '', '"$HOME";echo $(abc)', 'a\\b']);
assert.equal(basename(process.cwd()), 'hello-world');
assert.equal(process.env.GPUI_DAP_LITERAL, '"value;$HOME"');
assert.equal(process.env.TERM_PROGRAM, undefined);
console.log('Fixture ready ' + process.pid);
process.stdin.once('data', () => {
  console.log('Fixture complete');
  process.exit(0);
});
