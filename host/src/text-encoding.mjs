import { extname } from 'node:path';
import languages from './file-languages.json' with { type: 'json' };

// Local file opens delegate decoding to the native editor. Unknown VS Code
// identifiers use the normal file detection path instead of forcing a codec.
const nativeEncodings = new Set([
  'utf8', 'utf8bom', 'utf16le', 'utf16be',
  'windows1250', 'windows1251', 'windows1252', 'windows1253', 'windows1254',
  'windows1255', 'windows1256', 'windows1257', 'windows1258', 'windows874',
  'iso88591', 'iso88592', 'iso88593', 'iso88594', 'iso88595', 'iso88596', 'iso88597', 'iso88598',
  'iso885910', 'iso885913', 'iso885914', 'iso885915', 'iso885916',
  'macroman', 'cp866', 'koi8r', 'koi8u', 'gbk', 'gb18030', 'big5hkscs', 'shiftjis', 'eucjp', 'euckr',
]);

export function openEncoding(id) {
  return nativeEncodings.has(id) ? id : undefined;
}

// UTF-8 decoding preserves the file's actual BOM, independent of the requested
// variant. Changing a file's BOM is a save operation.
export function matchesEncoding(requested, actual) {
  return requested === actual || (requested === 'utf8' && actual === 'utf8bom')
    || (requested === 'utf8bom' && actual === 'utf8');
}

// Use the native editor's initial language and precedence. A language
// override in user settings beats an unscoped folder setting. Search
// snapshots one resolver per folder, so settings are stable while walking.
export function fileEncodings(configuration, folder) {
  const layers = [configuration.folders[folder?.index]?.[1], configuration.workspace,
    configuration.userLocal].filter(Boolean);
  const defaults = layers.map(layer => layer.getValue('files.encoding')).find(id => id !== undefined);
  const cache = new Map();
  return path => {
    const extension = extname(path).slice(1).toLowerCase();
    const language = Object.hasOwn(languages, extension) ? languages[extension] : 'plaintext';
    if (!cache.has(language)) {
      const override = layers.map(layer => layer.getOverrideValue('files.encoding', language))
        .find(id => id !== undefined);
      cache.set(language, openEncoding(override ?? defaults) ?? 'utf8');
    }
    return cache.get(language);
  };
}

const labels = {
  utf8: 'utf-8', utf8bom: 'utf-8', utf16le: 'utf-16le', utf16be: 'utf-16be',
  macroman: 'macintosh', koi8r: 'koi8-r', koi8u: 'koi8-u', big5hkscs: 'big5',
  shiftjis: 'shift_jis', eucjp: 'euc-jp', euckr: 'euc-kr',
};

function signature(bytes) {
  if (bytes[0] === 0xff && bytes[1] === 0xfe) return 'utf16le';
  if (bytes[0] === 0xfe && bytes[1] === 0xff) return 'utf16be';
  if (bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf) return 'utf8';
}

// Keep exactly one Unicode BOM in the raw snapshot for conflict detection.
// JS TextDecoder aliases ISO-8859-1 to Windows-1252, which changes 0x80–9F.
export function decodeText(bytes, fallback = 'utf8', forced) {
  const id = forced ?? signature(bytes) ?? fallback;
  const label = labels[id] ?? id.replace(/^windows/, 'windows-').replace(/^iso8859/, 'iso-8859-');
  const original = id === 'iso88591'
    ? Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString('latin1')
    : new TextDecoder(label, { fatal: true, ignoreBOM: true }).decode(bytes);
  if (original.includes('\0')) throw new Error('Binary file');
  if (Buffer.byteLength(original) > 16 * 1024 * 1024) throw new Error('Decoded text exceeds 16 MiB');
  const encoding = id === 'utf8' || id === 'utf8bom' ? undefined : id;
  const text = !encoding || encoding.startsWith('utf16') ? original.replace(/^\uFEFF/, '') : original;
  return { original, encoding, text };
}
