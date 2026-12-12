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
