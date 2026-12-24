// Makes the pictures in docs/ again: node scripts/docs-pictures.mjs [BINARY]
// It needs what scripts/desktop-checks.mjs needs, which also runs the same workflow.
import { spawnSync } from 'node:child_process';
import { copyFile, mkdtemp, readdir, realpath, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { environment, parse } from './desktop-checks.mjs';

const docs = resolve(import.meta.dirname, '..', 'docs');
const binary = process.argv[2] ? resolve(process.argv[2]) : parse([]).binary;
const dir = await mkdtemp(join(await realpath(tmpdir()), 'gpui-'));
try {
  const env = await environment(dir, 'CODE_GPUI_DOCS_PICTURES_PROBE');
  const run = spawnSync(binary, ['--smoke-test'], { cwd: dir, env, encoding: 'utf8', timeout: 320000 });
  if (run.error) throw run.error;
  if (run.status !== 0) throw new Error(run.stderr || `Ended with ${run.status}`);
  const made = join(dir, 'target', 'smoke');
  for (const file of await readdir(made)) {
    const name = file.match(/^docs-(.+\.png)$/)?.[1];
    if (!name) continue;
    await copyFile(join(made, file), join(docs, name));
    console.log(`docs/${name}`);
  }
} finally {
  await rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}
