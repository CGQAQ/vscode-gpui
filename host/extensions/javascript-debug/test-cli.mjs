// Tests of extensions that somebody has set up with the package @vscode/test-cli.
// It reads its own file, and says how a window has to start for each kind of test.
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { promisify } from 'node:util';
import { words } from './launch.mjs';

const run = promisify(execFile);
const PROGRAM = 'node_modules/@vscode/test-cli/out/bin.mjs';

/** The program of the package, as the folder of its file or one above it has it. */
function findProgram(file) {
  for (let dir = dirname(file); ; dir = dirname(dir)) {
    const path = join(dir, PROGRAM);
    if (existsSync(path)) return path;
    if (dir === dirname(dir)) throw new Error(`Cannot find \`@vscode/test-cli\` installed in ${dirname(file)}`);
  }
}

/** The tests that a file names. */
async function read(file) {
  try {
    const { stdout } = await run(process.execPath, [findProgram(file), '--config', file, '--list-configuration'],
      { cwd: dirname(file), env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' }, windowsHide: true, maxBuffer: 1e8 });
    return JSON.parse(stdout);
  } catch (error) {
    throw new Error(`Cannot read the tests in ${file}: ${error.stderr?.trim() || error.message}`);
  }
}

/** A configuration for a window with one kind of test. Without a name, `choose` asks which one. */
export async function withTests(config, choose) {
  const { testConfiguration: file, testConfigurationLabel: name, args } = config;
  const all = (await read(file)).map((test, i) => ({ ...test, label: test.config?.label || `#${i + 1}` }));
  if (!all.length) throw new Error(`There are no tests in ${file}.`);
  let test = name ? all.find(({ label }) => label === name) : all[0];
  if (!test) throw new Error(`Cannot find "${name}" in ${file}. It has ${all.map(({ label }) => `"${label}"`).join(', ')}.`);
  if (!name && all.length > 1) test = await choose(all);
  if (!test) return;
  const { launchArgs = [] } = test.config ?? {}, option = (name, values) => [values ?? []].flat().map(value => `--${name}=${value}`);
  return {
    ...config, env: { ...config.env, ...test.env },
    args: [...typeof args === 'string' ? words(args) : args ?? [], ...launchArgs,
      ...option('extensionDevelopmentPath', test.extensionDevelopmentPath), ...option('extensionTestsPath', test.extensionTestsPath)],
  };
}
