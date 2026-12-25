// Which Git runs on this computer.
import { execFile } from 'node:child_process';
import { access, constants, stat } from 'node:fs/promises';
import { delimiter, isAbsolute, join } from 'node:path';

const isWindows = process.platform === 'win32';

async function isProgram(path) {
  try {
    if (!(await stat(path)).isFile()) return false;
    if (!isWindows) await access(path, constants.X_OK);
    return true;
  } catch { return false; }
}

const run = (program, args) => new Promise(resolve => {
  execFile(program, args, { timeout: 15000, windowsHide: true, cwd: isWindows ? process.env.SystemRoot : '/' }, (error, stdout) => resolve(error ? undefined : stdout));
});

/** Without the developer tools, the Git of macOS only opens a dialog that offers them. */
const isPlaceholder = async path => process.platform === 'darwin' && path === '/usr/bin/git' && await run('/usr/bin/xcode-select', ['-p']) === undefined;

function* places(setting) {
  for (const path of [setting].flat()) if (typeof path === 'string') yield path;
  // Never a program of the folder where this one has started.
  const name = isWindows ? 'git.exe' : 'git';
  for (const folder of (process.env.PATH ?? process.env.Path ?? '').split(delimiter)) yield join(folder || '.', name);
  if (!isWindows) return;
  const { ProgramW6432, ProgramFiles, LocalAppData } = process.env;
  for (const folder of [ProgramW6432, process.env['ProgramFiles(x86)'], ProgramFiles, LocalAppData && join(LocalAppData, 'Programs')])
    if (folder) yield join(folder, 'Git', 'cmd', name);
}

/** The first Git that works, with its version. `setting` is a path or several. */
export async function findGit(setting) {
  for (const path of places(setting)) {
    if (!isAbsolute(path) || !await isProgram(path) || await isPlaceholder(path)) continue;
    const version = /^git version (\S.*)/.exec(await run(path, ['--version']) ?? '')?.[1];
    if (version) return { path, version: version.trim() };
  }
}
