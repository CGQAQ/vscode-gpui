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
  const from = URI.file(base);
  return same(extUriBiasedIgnorePathCase.joinPath(from, folder), URI.revive(cwd)) ? from : cwd;
}

// The files and folders for a command line come from the code of VS Code, so
// `.`, `..`, `~`, CDPATH, links and quoting are the same.
export function terminalResources(setting) {
  const service = new TerminalCompletionService(
    { getValue: setting }, files, { getUriLabel: uri => label(uri.fsPath) }, { trace() {} });
  return (options, { commandLine, cursorIndex }, provider, shell, base, env) => {
    // HOME and CDPATH of the shell count, if it tells them.
    const capabilities = { get: kind => kind === TerminalCapability.ShellEnvDetection && env ? { env: { value: env } } : undefined };
    const cwd = start(options.cwd, commandLine.slice(0, cursorIndex), base);
    return service.resolveResources({ ...options, cwd }, commandLine, cursorIndex, provider, capabilities, shell);
  };
}
