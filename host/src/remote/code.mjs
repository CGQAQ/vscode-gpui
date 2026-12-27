// What `code` in a terminal of the other computer wants from the window. The
// program is one of the server, and the server only lets these commands through.
import { URI } from 'vs/base/common/uri.js';

/** An address of the server. It says itself that its files are over there. */
const address = uri => typeof uri === 'string' ? uri : URI.revive(uri).toString();

const kinds = { fileUri: 'file', folderUri: 'folder', workspaceUri: 'workspace' };
const target = item => {
  const kind = Object.keys(kinds).find(kind => item[kind]);
  return kind && { kind: kinds[kind], uri: address(item[kind]) };
};

const orders = {
  '_remoteCLI.windowOpen': (targets, { diffMode, mergeMode, addMode, removeMode, gotoLineMode, forceReuseWindow, forceNewWindow, preferNewWindow, waitMarkerFileURI, remoteAuthority } = {}) => ({
    command: 'open', targets: targets.map(target).filter(Boolean),
    diff: !!diffMode, merge: !!mergeMode, add: !!addMode, remove: !!removeMode, goto: !!gotoLineMode,
    reuse: !!forceReuseWindow, fresh: !!forceNewWindow, roams: !!preferNewWindow,
    marker: waitMarkerFileURI ? address(waitMarkerFileURI) : undefined,
    // Nothing means the computer of the window, and `null` this one.
    local: remoteAuthority === null, authority: remoteAuthority ?? undefined,
  }),
  '_remoteCLI.openExternal': uri => ({ command: 'external', link: address(uri) }),
  '_remoteCLI.getSystemStatus': () => ({ command: 'status' }),
  '_remoteCLI.manageExtensions': ({ list, install, uninstall, force }) => ({
    command: 'extensions',
    list: list ? { versions: !!list.showVersions, category: list.category } : undefined,
    install: (install ?? []).map(address), uninstall: (uninstall ?? []).map(address), force: !!force,
  }),
};

/** The order in words of the app, or nothing for a command that isn't one of these. */
export const orderOf = (command, values = []) => Object.hasOwn(orders, command) ? orders[command](...values) : undefined;
