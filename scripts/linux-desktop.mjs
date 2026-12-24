// Puts a build of Code GPUI into the menu of a Linux desktop, for the current
// user, together with the address code-gpui: and the files of workspaces. A
// package for a distribution can take the files of assets/linux as they are.
import { spawnSync } from 'node:child_process';
import { accessSync, constants, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

const repo = resolve(import.meta.dirname, '..');
/** What goes where, below ~/.local/share or /usr/share. */
export const files = {
  'applications/code-gpui.desktop': 'assets/linux/code-gpui.desktop',
  'applications/code-gpui-url-handler.desktop': 'assets/linux/code-gpui-url-handler.desktop',
  'mime/packages/code-gpui-workspace.xml': 'assets/linux/code-gpui-workspace.xml',
  'icons/hicolor/128x128/apps/code-gpui.png': 'assets/icon/code-gpui.png',
  'icons/hicolor/scalable/apps/code-gpui.svg': 'assets/icon/code-gpui.svg',
};

/** A path as one word of Exec. The file has its own escapes around those of the word. */
export function word(path) {
  // GNOME looks for a program with "%%" in its name, although that means "%".
  if (/[\0-\x1f\x7f%]/.test(path)) throw new Error('No menu can start a program with this path: ' + path);
  const quoted = '"' + path.replace(/["`$\\]/g, '\\$&') + '"';
  return quoted.replaceAll('\\', '\\\\');
}

export function install(share, program) {
  for (const [to, from] of Object.entries(files)) {
    let data = readFileSync(join(repo, from));
    if (to.endsWith('.desktop')) {
      data = data.toString().replace(/^Exec=code-gpui/gm, () => 'Exec=' + word(program));
    }
    mkdirSync(dirname(join(share, to)), { recursive: true });
    writeFileSync(join(share, to), data);
  }
}

export function remove(share) {
  for (const file of Object.keys(files)) rmSync(join(share, file), { force: true });
}

/** Desktops find new entries without these too, but some only after the next login. */
function refresh(share) {
  for (const [program, folder] of [['update-desktop-database', 'applications'], ['update-mime-database', 'mime']]) {
    const { error, status } = spawnSync(program, [join(share, folder)], { stdio: 'inherit' });
    if (error || status) console.log(`${program} did not run. Log in again if something is missing.`);
  }
}

if (process.argv[1] === import.meta.filename) {
  const [option, ...rest] = process.argv.slice(2);
  if (rest.length || ![undefined, '--debug', '--remove'].includes(option)) {
    throw new Error('Usage: node scripts/linux-desktop.mjs [--debug | --remove]');
  }
  if (process.platform !== 'linux') throw new Error('This is for Linux.');
  const share = process.env.XDG_DATA_HOME || join(homedir(), '.local/share');
  if (option === '--remove') {
    remove(share);
  } else {
    const target = resolve(repo, process.env.CARGO_TARGET_DIR || 'target');
    const program = join(target, option ? 'debug' : 'release', 'code-gpui');
    accessSync(program, constants.X_OK);
    install(share, program);
  }
  refresh(share);
}
