import { constants } from 'node:fs';
import { access, readdir, realpath, stat } from 'node:fs/promises';
import { Schemas } from 'vs/base/common/network.js';
import { isAbsolute } from 'node:path';
import { extUriBiasedIgnorePathCase } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { TerminalCapability } from 'vs/platform/terminal/common/capabilities/capabilities.js';
import { TerminalCompletionService } from 'vs/workbench/contrib/terminalContrib/suggest/browser/terminalCompletionService.js';

/** Files that only a shell in a big folder would ever list. */
const most = 20000;

function local(uri) {
  if (uri.scheme !== Schemas.file || !isAbsolute(uri.fsPath)) throw new Error('Only local folders can be listed');
  return uri.fsPath;
}

async function child(folder, entry) {
  const resource = extUriBiasedIgnorePathCase.joinPath(folder, entry.name);
  const link = entry.isSymbolicLink();
  // A link counts as what it leads to.
  const info = link ? await stat(resource.fsPath).catch(() => undefined) : entry;
  if (!info) return;
  const isFile = info.isFile();
  const executable = isFile && process.platform !== 'win32'
    && await access(resource.fsPath, constants.X_OK).then(() => true, () => false);
  return { name: entry.name, resource, isFile, isDirectory: info.isDirectory(), isSymbolicLink: link, executable };
}

const files = {
  async stat(uri) { return stat(local(uri)); },
  async resolve(uri) {
    const entries = await readdir(local(uri), { withFileTypes: true });
    const children = await Promise.all(entries.slice(0, most).map(entry => child(uri, entry)));
    return { resource: uri, children: children.filter(Boolean) };
  },
  async realpath(uri) { return URI.file(await realpath(local(uri))); },
  // Only the case of names is asked for.
  hasCapability: () => process.platform === 'linux',
};

const label = path => process.platform === 'win32' ? path.replace(/^[a-z]:/, drive => drive.toUpperCase()) : path;

/** A path of another computer as it is written there. */
function labelThere({ path }) {
  const drive = /^\/([a-z]):/i.exec(path);
  return drive ? drive[1].toUpperCase() + path.slice(2).replaceAll('/', '\\') : path;
}

/** The files of another computer. Whether one can be run costs a question for each of them. */
function filesThere({ authority, files }, runs) {
  const own = uri => {
    if (uri.scheme !== 'vscode-remote' || uri.authority !== authority) throw new Error('Only folders of the other computer can be listed');
    return uri;
  };
  return {
    stat: async uri => files().stat(own(uri)),
    resolve: async uri => files().resolve(own(uri), { resolveMetadata: runs }),
    realpath: async uri => files().realpath(own(uri)),
    hasCapability: (uri, capability) => files().hasCapability(uri, capability),
  };
}

/** A folder that a shell of another computer or the window tells, as an address. */
export function folderThere({ authority }, folder) {
  if (typeof folder !== 'string') return;
  if (/^[a-z][a-z\d+.-]+:\/\//i.test(folder)) return URI.parse(folder, true);
  const path = folder.replace(/^[a-z]:/i, '/$&');
  return URI.from({ scheme: 'vscode-remote', authority, path: path === folder ? folder : path.replaceAll('\\', '/') });
}

const same = (a, b) => extUriBiasedIgnorePathCase.isEqual(
  extUriBiasedIgnorePathCase.removeTrailingPathSeparator(a), extUriBiasedIgnorePathCase.removeTrailingPathSeparator(b));

// The extension of VS Code goes into the folder that is typed, and then the
// service goes into the same one again, except for names that begin with a dot.
// The folder of the shell is where a typed path begins.
function start(cwd, typed, base) {
  if (!base || !cwd) return cwd;
  const word = typed.split(/(?<!\\) /).at(-1).replace(/^[a-zA-Z_]+=(?=.)/, '');
  const folder = word.replace(/[^/\\]*$/, '').replaceAll('\\ ', ' ').replaceAll('\\', '/');
  if (!folder || /^(\.\.?\/|\/|~|[a-z]:)/i.test(folder)) return cwd;
  const from = typeof base === 'string' ? URI.file(base) : base;
  return same(extUriBiasedIgnorePathCase.joinPath(from, folder), URI.revive(cwd)) ? from : cwd;
}

// The files and folders for a command line come from the code of VS Code, so
// `.`, `..`, `~`, CDPATH, links and quoting are the same.
export function terminalResources(setting, far) {
  const over = (files, name) => new TerminalCompletionService({ getValue: setting }, files, { getUriLabel: name }, { trace() {} });
  const near = far ? undefined : over(files, uri => label(uri.fsPath));
  return (options, { commandLine, cursorIndex }, provider, shell, base, env) => {
    // Only the first word has to be a program, and Windows has no mark for them.
    const first = !/(?<!\\) /.test(commandLine.slice(0, cursorIndex));
    const service = near ?? over(filesThere(far, first && options.pathSeparator === '/'), labelThere);
    // The variables of this computer say nothing about the other one.
    const home = far?.home()?.path;
    if (far) env = { HOME: home, USERPROFILE: home, ...env };
    // HOME and CDPATH of the shell count, if it tells them.
    const capabilities = { get: kind => kind === TerminalCapability.ShellEnvDetection && env ? { env: { value: env } } : undefined };
    const cwd = start(options.cwd, commandLine.slice(0, cursorIndex), base);
    return service.resolveResources({ ...options, cwd }, commandLine, cursorIndex, provider, capabilities, shell);
  };
}
