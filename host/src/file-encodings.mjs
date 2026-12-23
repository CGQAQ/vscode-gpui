import { fileLanguage } from './modes.mjs';
import { openEncoding } from './text-encoding.mjs';

// Use the native editor's initial language and precedence. A language
// override in user settings beats an unscoped folder setting. Search
// snapshots one resolver per folder, so settings are stable while walking.
export function fileEncodings(configuration, folder) {
  const layers = [configuration.folders[folder?.index]?.[1], configuration.workspace,
    configuration.userLocal].filter(Boolean);
  const defaults = layers.map(layer => layer.getValue('files.encoding')).find(id => id !== undefined);
  const cache = new Map();
  return path => {
    const language = fileLanguage(path);
    if (!cache.has(language)) {
      const override = layers.map(layer => layer.getOverrideValue('files.encoding', language))
        .find(id => id !== undefined);
      cache.set(language, openEncoding(override ?? defaults) ?? 'utf8');
    }
    return cache.get(language);
  };
}
