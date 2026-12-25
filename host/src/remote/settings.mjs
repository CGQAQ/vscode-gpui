// The settings on another computer: those of the machine, which its server
// keeps, and those of the folder, once the user trusts it.
import { VSBuffer } from 'vs/base/common/buffer.js';
import { DisposableStore } from 'vs/base/common/lifecycle.js';
import { URI } from 'vs/base/common/uri.js';
import { FileOperationResult } from 'vs/platform/files/common/files.js';

const names = ['tasks', 'launch', 'mcp'];

/** Whether the user's settings here can have a setting while the folder is elsewhere. */
export const isLocal = scope => !['machine', 'machine-overridable', 'application-machine'].includes(scope);
/** Whether the settings of the other computer can have it. */
export const isElsewhere = scope => scope !== 'application';

/** `machine` and `folder` are addresses, and `files` is the service for all files. */
export function farSettings({ files, machine, folder }) {
  const places = new Map(machine ? [['userRemote', new Map([[undefined, machine]])]] : []);
  if (folder) places.set('workspace', new Map([[undefined, 'settings'], ...names.map(name => [name, name])]
    .map(([kind, name]) => [kind, URI.joinPath(folder, '.vscode', name + '.json')])));
  const following = new DisposableStore();
  return {
    has: scope => places.has(scope),
    scopes: () => [...places.keys()],
    /** The files beside the settings that count as settings, too. */
    kinds: scope => [...places.get(scope).keys()].filter(Boolean),
    path: (scope, kind) => places.get(scope).get(kind),
    label: uri => uri.toString(),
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
