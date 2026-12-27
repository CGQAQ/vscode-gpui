// The settings that aren't on a disk here: those of another computer, which its
// server keeps, and those of folders, once the user trusts them.
import { VSBuffer } from 'vs/base/common/buffer.js';
import { DisposableStore } from 'vs/base/common/lifecycle.js';
import { isEqualOrParent } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { FileOperationResult } from 'vs/platform/files/common/files.js';
import { USER_LOCAL_AND_REMOTE_SETTINGS } from 'vs/platform/request/common/request.js';

const names = ['tasks', 'launch', 'mcp'];

/** Whether the user's settings here can have a setting while the folder is elsewhere. */
export const isLocal = scope => !['machine', 'machine-overridable', 'application-machine'].includes(scope);
/** Whether the settings of the other computer can have it. */
export const isElsewhere = scope => scope !== 'application';

const SHARED = 'http.useLocalProxyConfiguration';
/** These count from the file over there too, once extensions there don't share the proxy of this computer. */
export const proxySettings = [...USER_LOCAL_AND_REMOTE_SETTINGS, 'http.webSocketAdditionalSupport'];

/** Which files have settings of a workspace that isn't on a disk. With one folder alone, they are those of the workspace. */
export function ownSettings({ configuration, folders }) {
  if (!configuration && folders.length < 2) return { folder: folders.find(({ uri }) => uri.scheme !== 'file')?.uri };
  return { folders, file: configuration?.scheme === 'vscode-remote' ? configuration : undefined };
}

/**
 * `machine` and `folder` are addresses, and `files` is the service for all files. The settings of
 * `folder` or in the workspace `file` are those of the workspace, and each of `folders` has some of its
 * own. `shares` is what the server says about the proxy, unless a setting does.
 */
export function farSettings({ files, machine, shares = false, folder, file, folders = [] }) {
  const places = new Map(machine ? [['userRemote', new Map([[undefined, machine]])]] : []);
  const inside = folder => new Map([[undefined, 'settings'], ...names.map(name => [name, name])]
    .map(([kind, name]) => [kind, URI.joinPath(folder, '.vscode', name + '.json')]));
  if (file) places.set('workspace', new Map([[undefined, file]]));
  else if (folder) places.set('workspace', inside(folder));
  // The others are on a disk. Each keeps its number in the whole list.
  folders = folders.map(({ uri }, index) => ({ uri, index })).filter(({ uri }) => uri.scheme !== 'file');
  for (const { uri, index } of folders) places.set(index, inside(uri));
  const following = new DisposableStore();
  return {
    has: scope => places.has(scope),
    /** Whether the file has more than settings: that of a workspace. */
    isShared: scope => !!file && scope === 'workspace',
    scopes: () => [...places.keys()],
    /** The files beside the settings that count as settings, too. */
    kinds: scope => [...places.get(scope).keys()].filter(Boolean),
    path: (scope, kind) => places.get(scope).get(kind),
    label: uri => uri.toString(),
    /** What the file of the user over there says about its own proxy. */
    proxy: raw => raw[SHARED] ?? shares ? {} : Object.fromEntries(proxySettings.filter(key => Object.hasOwn(raw, key)).map(key => [key, raw[key]])),
    folders,
    /** The innermost folder with a file. */
    around: uri => folders.filter(folder => isEqualOrParent(uri, folder.uri)).sort((a, b) => b.uri.path.length - a.uri.path.length)[0],
    /** A file that isn't there has no text. */
    async read(uri) {
      try {
        return (await files.readFile(uri)).value.toString();
      } catch (error) {
        if (error.fileOperationResult === FileOperationResult.FILE_NOT_FOUND) return '';
        throw error;
      }
    },
    write: (uri, text) => files.writeFile(uri, VSBuffer.fromString(text)),
    /** `changed` gets the scope of a file that somebody writes. */
    follow(changed) {
      for (const uris of places.values()) following.add(files.watch(URI.joinPath(uris.get(undefined), '..'), { recursive: false, excludes: [] }));
      following.add(files.onDidFilesChange(event => {
        for (const [scope, uris] of places) if ([...uris.values()].some(uri => event.contains(uri))) changed(scope);
      }));
    },
    stop: () => following.dispose(),
  };
}
