import { randomUUID } from 'node:crypto';
import { cpSync, existsSync, readFileSync, renameSync, rmSync, watch as observe } from 'node:fs';
import { basename, join } from 'node:path';
import { profileFile, replaceState } from './profile-files.mjs';
import { storedKeys } from './inspect.mjs';

/**
 * The folder with what extensions store for all windows with a profile. `own`
 * is the one of a profile other than Default. A profile from before it had one
 * begins with what Default has. The other files there belong to the workbench.
 */
export function sharedState(dataDir, own) {
  const usual = join(dataDir, 'state', 'global');
  if (!own) return usual;
  if (!existsSync(own) && existsSync(usual)) {
    const part = own + '.' + randomUUID();
    try {
      cpSync(usual, part, { recursive: true, filter: path => path === usual || /^[0-9a-f]{64}\.json$/.test(basename(path)) });
      renameSync(part, own);
    } catch (error) {
      // Another window of the profile can be quicker.
      if (!existsSync(own)) throw error;
    } finally { rmSync(part, { recursive: true, force: true }); }
  }
  return own;
}

export function createStorage(stateFile, extensions) {
  const installed = new Map(extensions.map(e => [e.identifier.value, e.version]));
  const watched = new Set();
  // What this window knows of its extensions, to hear only news of others.
  const known = new Map(), files = new Map();
  const read = path => existsSync(path) ? readFileSync(path, 'utf8') : undefined;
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
    /** Extensions that came later. */
    add(list) { for (const e of list) installed.set(e.identifier.value, e.version); },
    profile: { selections, watched, list: () => storedKeys(stateFile, installed.keys()) },
    /** Calls `changed` with what another window stores. */
    follow(folder, changed) {
      const look = name => {
        const extension = files.get(name);
        if (!extension) return;
        try {
          const text = read(join(folder, name));
          if (text === undefined || text === known.get(extension)) return;
          known.set(extension, text);
          changed(extension, text);
        } catch (error) { console.warn(error); }
      };
      // The system does not always say which file it was.
      const watcher = observe(folder, { persistent: false }, (_, name) => { for (const file of name ? [name] : files.keys()) look(file); });
      watcher.on('error', error => console.warn(error));
    },
    service: {
      $initializeExtensionStorage(shared, extension) {
        const path = stateFile(shared, extension), text = read(path);
        if (shared && installed.has(extension)) {
          watched.add(extension);
          files.set(basename(path), extension);
          known.set(extension, text);
        }
        return text;
      },
      $setValue(shared, extension, value) {
        if (shared) known.set(extension, JSON.stringify(value));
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
