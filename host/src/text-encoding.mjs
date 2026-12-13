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

// Keep the BOM in the disk snapshot used to detect concurrent edits. Editor
// positions and diff text start after exactly one optional BOM.
export function decodeText(bytes) {
  const encoding = bytes[0] === 0xff && bytes[1] === 0xfe ? 'utf16le'
    : bytes[0] === 0xfe && bytes[1] === 0xff ? 'utf16be' : undefined;
  const label = encoding === 'utf16le' ? 'utf-16le' : encoding === 'utf16be' ? 'utf-16be' : 'utf-8';
  const original = new TextDecoder(label, { fatal: true, ignoreBOM: true }).decode(bytes);
  if (original.includes('\0')) throw new Error('Binary file');
  return { original, encoding, text: original.replace(/^\uFEFF/, '') };
}
