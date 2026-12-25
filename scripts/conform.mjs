// What the commands of VS Code's editor do to a text, as examples for the
// commands of the app. This runs VS Code's own unit tests in Node.
//   node scripts/conform.mjs [GROUP...]                 write src/workbench/smoke/conform/GROUP.json
//   node scripts/conform.mjs fuzz KIND COUNT SEED OUT   random texts and commands
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const groups = {
  lines: [
    'linesOperations/test/browser/linesOperations', 'linesOperations/test/browser/copyLinesCommand',
    'linesOperations/test/browser/moveLinesCommand', 'linesOperations/test/browser/sortLinesCommand',
    'wordOperations/test/browser/wordOperations', 'wordPartOperations/test/browser/wordPartOperations',
    'comment/test/browser/blockCommentCommand', 'comment/test/browser/lineCommentCommand',
    'caretOperations/test/browser/moveCarretCommand', 'cursorUndo/test/browser/cursorUndo',
    'multicursor/test/browser/multicursor', 'indentation/test/browser/indentation',
    'bracketMatching/test/browser/bracketMatching',
  ].map(name => `editor/contrib/${name}.test.ts`),
  typing: ['browser/controller/cursor', 'browser/controller/cursorMoveCommand', 'browser/commands/shiftCommand']
    .map(name => `editor/test/${name}.test.ts`),
  // Its test only says how many characters are selected.
  smart: [],
  // Made up, and always the same ones.
  snippets: [],
};
// These are not commands: the unit test of the comparison reads them.
const diffs = 'src/workbench/diff/fixtures.json';
const temp = mkdtempSync(join(tmpdir(), 'conform-'));
const run = (script, ...args) => {
  const env = { ...process.env, NODE_PATH: join(root, 'host/node_modules') };
  const { status } = spawnSync(process.execPath, [join(root, 'scripts/conform', script), ...args], { stdio: 'inherit', env });
  if (status !== 0) throw Error(`${script} failed`);
};
const [first, ...rest] = process.argv.slice(2);
try {
  if (!first || first === 'diffs') run('diffs.mjs', join(root, diffs));
  const editor = join(temp, 'editor.cjs');
  run('bundle.mjs', editor, 'editor/editor.all.ts');
  const file = name => join(temp, name);
  if (first === 'fuzz') {
    const [kind, count, seed, out] = rest;
    run('fuzz.mjs', file('in.json'), kind, count, seed);
    run('replay.cjs', editor, file('in.json'), file('out.json'));
    run('finish.mjs', resolve(out), file('out.json'));
  } else if (first !== 'diffs') for (const group of first ? [first, ...rest] : Object.keys(groups)) {
    const records = groups[group].map((test, n) => {
      console.log(test);
      run('bundle.mjs', file(`${n}.cjs`), test);
      run('record.cjs', file(`${n}.cjs`), file(`${n}.json`));
      return file(`${n}.json`);
    });
    if (group === 'smart') run('smart.mjs', file('in.json'));
    else if (group === 'snippets') run('fuzz.mjs', file('in.json'), 'snippets', 200, 1);
    else run('cases.mjs', file('in.json'), ...records);
    run('replay.cjs', editor, file('in.json'), file('out.json'));
    run('finish.mjs', join(root, `src/workbench/smoke/conform/${group}.json`), file('out.json'));
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
