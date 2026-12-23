import { existsSync, readFileSync } from 'node:fs';
import { profileFile, replaceState } from './profile-files.mjs';
import { storedKeys } from './inspect.mjs';

export function createStorage(stateFile, extensions) {
  const installed = new Map(extensions.map(e => [e.identifier.value, e.version]));
  const watched = new Set();
  const invalid = new Set();
  // Match the pinned storage service's per-version scope. Keep the selection
  // outside the extension memento so extension data cannot opt itself in.
  const keysFile = (id, version) => stateFile(true, 'extensionKeys/' + id.toLowerCase() + '@' + version);

  function valid(keys) {
    return Array.isArray(keys) && keys.length <= 1024 &&
      keys.every(k => typeof k === 'string' && k.length <= 256);
  }

  function* selections() {
    for (const [id, version] of installed) {
      if (invalid.has(id)) continue;
      const registration = profileFile(keysFile(id, version));
      if (registration.text === undefined) continue;
      const keys = JSON.parse(registration.text);
      if (!valid(keys) || !keys.length) continue;
      yield { id, keys: new Set(keys), registration, path: stateFile(true, id), valid: () => !invalid.has(id) };
    }
  }

  return {
    profile: { selections, watched, list: () => storedKeys(stateFile, installed.keys()) },
    service: {
      $initializeExtensionStorage(shared, extension) {
        if (shared && installed.has(extension)) watched.add(extension);
        const path = stateFile(shared, extension);
        return existsSync(path) ? readFileSync(path, 'utf8') : undefined;
      },
      $setValue(shared, extension, value) {
        replaceState(stateFile(shared, extension), value);
      },
      $registerExtensionStorageKeysToSync({ id, version }, keys) {
        if (!installed.has(id) || installed.get(id) !== version) return;
        // A failed or malformed replacement must not expose the previous list.
        invalid.add(id);
        replaceState(keysFile(id, version), valid(keys) ? [...new Set(keys)] : []);
        invalid.delete(id);
      },
    },
  };
}
