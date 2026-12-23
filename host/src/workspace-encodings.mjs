import { dirname, extname, join } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { encodingExists, UTF8, UTF8_with_bom, UTF16le, UTF16be } from 'vs/workbench/services/textfile/common/encoding.js';
import languages from './file-languages.json' with { type: 'json' };
import { detectMode } from './modes.mjs';
import { containingFolder, isWithin } from './workspace.mjs';

// The upstream extension host owns the byte streams, detection and codecs.
// Resolve the resource policy for each call so open models and changes to
// folder or language settings are visible without restarting the host.
export function workspaceEncodings({ init, docs, configuration }) {
  const folders = init.workspace.folders;
  const data = dirname(init.environment.globalStorageHome.fsPath);
  const settings = join(data, 'settings.json');
  const profiles = join(data, 'profiles');

  function policy(resource) {
    const uri = URI.revive(resource);
    const path = uri?.scheme === 'file' ? uri.fsPath : undefined;
    const folder = path && containingFolder(folders, path);
    const extension = extname(uri?.path ?? '');
    const forceUtf8 = extension === '.code-workspace' || path === settings || (path && isWithin(profiles, path))
      || (path && folders.some(f => isWithin(join(f.uri.fsPath, '.vscode'), path)));
    const document = path ? docs.editorDocument(path) : uri && docs.virtual.get(uri.toString());
    const language = document?.languageId ?? (uri && (detectMode(path ?? uri.path, '')
      ?? languages[extension.slice(1).toLowerCase()] ?? 'plaintext'));
    const layers = [configuration.folders[folder?.index]?.[1], configuration.workspace,
      configuration.userLocal, configuration.defaults].filter(Boolean);
    function value(key) {
      if (language) {
        for (const layer of layers) {
          const override = layer.getOverrideValue(key, language);
          if (override !== undefined) return override;
        }
      }
      for (const layer of layers) {
        const item = layer.getValue(key);
        if (item !== undefined) return item;
      }
    }
    async function validated(preferred) {
      const id = preferred || value('files.encoding');
      if (forceUtf8 || !id || typeof id !== 'string' || id === UTF8) return UTF8;
      return await encodingExists(id) ? id : UTF8;
    }
    function read(explicit, detected) {
      if (explicit === UTF8 && detected === UTF8_with_bom) return validated(UTF8_with_bom);
      // A configured BOM is a write preference. Without a detected signature
      // the corresponding read defaults to plain UTF-8.
      return validated(explicit || detected || (value('files.encoding') === UTF8_with_bom ? UTF8 : undefined));
    }
    return { value, validated, read };
  }

  return {
    async $resolveEncoding(resource, options) {
      const encoding = await policy(resource).validated(options?.encoding);
      return { encoding, addBOM: [UTF8_with_bom, UTF16le, UTF16be].includes(encoding) };
    },
    async $resolveDecoding(resource, options) {
      const { value, read } = policy(resource);
      const candidates = value('files.candidateGuessEncodings');
      return {
        preferredEncoding: await read(options?.encoding),
        guessEncoding: value('files.autoGuessEncoding') === true,
        candidateGuessEncodings: Array.isArray(candidates) ? candidates.filter(id => typeof id === 'string') : [],
      };
    },
    $validateDetectedEncoding(resource, detected, options) {
      return policy(resource).read(options?.encoding, detected);
    },
  };
}
