import { open } from 'node:fs/promises';
import { dirname, extname, join } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { extUri } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { detectEncodingFromBuffer, encodingExists, UTF8, UTF8_with_bom, UTF16le, UTF16be } from 'vs/workbench/services/textfile/common/encoding.js';
import { fileLanguage } from './modes.mjs';
import { isThere } from './remote/authorities.mjs';
import { keyOf, resourceOf } from './texts.mjs';
import { containingFolder, isWithin } from './workspace.mjs';

// As much as VS Code looks at.
const SAMPLE = 512 * 128;

async function firstBytes(path) {
  const file = await open(path);
  try {
    const { buffer, bytesRead } = await file.read(Buffer.alloc(SAMPLE), 0, SAMPLE, 0);
    return VSBuffer.wrap(buffer.subarray(0, bytesRead));
  } finally {
    await file.close();
  }
}

// The upstream extension host owns the byte streams, detection and codecs.
// Resolve the resource policy for each call so open models and changes to
// folder or language settings are visible without restarting the host.
export function workspaceEncodings({ init, folders: open, docs, configuration }) {
  const folders = init.workspace.folders;
  const data = dirname(init.environment.globalStorageHome.fsPath);
  const settings = join(data, 'settings.json');
  const profiles = join(data, 'profiles');

  function policy(resource) {
    const uri = URI.revive(resource), far = isThere(uri);
    const path = uri?.scheme === 'file' ? uri.fsPath : undefined;
    const folder = path && containingFolder(folders, path);
    const extension = extname(uri?.path ?? '');
    const forceUtf8 = extension === '.code-workspace' || path === settings || (path && isWithin(profiles, path))
      || (path && folders.some(f => isWithin(join(f.uri.fsPath, '.vscode'), path)))
      || (far && open.some(f => extUri.isEqualOrParent(uri, URI.joinPath(f.uri, '.vscode'))));
    const document = path || far ? docs.editorDocument(keyOf(uri)) : uri && docs.virtual.get(uri.toString());
    const language = document?.languageId ?? (uri && fileLanguage(path ?? uri.path));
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

  const service = {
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
  /** What the encoding of a file might be, by its first bytes. */
  async function guess(path) {
    const uri = resourceOf(path);
    const candidates = (await service.$resolveDecoding(uri)).candidateGuessEncodings;
    const sample = isThere(uri) ? (await docs.files.readFile(uri, { length: SAMPLE })).value : await firstBytes(path);
    const { encoding } = await detectEncodingFromBuffer({ buffer: sample, bytesRead: sample.byteLength }, true, candidates);
    return encoding && await encodingExists(encoding) ? encoding : undefined;
  }
  return { service, guess, read: (resource, explicit, detected) => policy(resource).read(explicit, detected) };
}
