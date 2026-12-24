// The part of "file-type" that the Git extension uses: what the first bytes of
// a file say about it. These are the kinds that an editor can show, or name.
const kinds = [
  [0, '89504e470d0a1a0a', 'image/png'], [0, 'ffd8ff', 'image/jpeg'], [0, '47494638', 'image/gif'],
  [8, '57454250', 'image/webp'], [0, '424d', 'image/bmp'], [0, '00000100', 'image/x-icon'],
  [0, '49492a00', 'image/tiff'], [0, '4d4d002a', 'image/tiff'], [4, '6674797061766966', 'image/avif'],
  [0, '25504446', 'application/pdf'], [0, '504b0304', 'application/zip'], [0, '1f8b', 'application/gzip'],
  [0, '377abcaf271c', 'application/x-7z-compressed'], [0, '0061736d', 'application/wasm'],
  [0, '774f4646', 'font/woff'], [0, '774f4632', 'font/woff2'], [0, '4f54544f', 'font/otf'], [0, '0001000000', 'font/ttf'],
  [0, '494433', 'audio/mpeg'], [0, 'fffb', 'audio/mpeg'], [0, '4f676753', 'audio/ogg'], [0, '664c6143', 'audio/x-flac'],
  [8, '57415645', 'audio/vnd.wave'], [4, '66747970', 'video/mp4'], [0, '1a45dfa3', 'video/webm'],
  [0, '4d5a', 'application/x-msdownload'], [0, '7f454c46', 'application/x-elf'],
];

export async function fileTypeFromBuffer(buffer) {
  const start = Buffer.from(buffer.subarray(0, 32)).toString('hex');
  const found = kinds.find(([at, bytes]) => start.startsWith(bytes, at * 2));
  return found && { mime: found[2] };
}
