import { FilePermission, FileSystemProviderCapabilities as Capabilities } from 'vs/platform/files/common/files.js';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { decodeText } from './text-encoding.mjs';

const limit = 16 * 1024 * 1024;
const checkSize = bytes => {
  if (bytes.byteLength > limit) throw new Error('Provider file exceeds 16 MiB');
};

// The proposed fsChunks capability permits short reads and writes. Bound
// both the wire buffers and the number of retries from a broken provider.
const chunkSize = 64 * 1024;
const maxChunks = 4096;

export async function writeProviderFile(call, caps, uri, stat, bytes) {
  // open({create:true}) cannot express overwrite:false or create:false.
  // Use descriptors only for large new files that may also be overwritten.
  // Existing targets and editor saves retain their single-write semantics.
  if (stat || bytes.byteLength <= chunkSize || bytes.byteLength > limit ||
      !(caps & Capabilities.FileOpenReadWriteClose)) {
    return call('$writeFile', uri, bytes, { create: true, overwrite: true });
  }
  const fd = await call('$open', uri, { create: true });
  try {
    let pos = 0;
    for (let n = 0; pos < bytes.byteLength; n++) {
      if (n >= maxChunks) throw new Error('Too many partial provider writes');
      const data = bytes.slice(pos, pos + chunkSize);
      const written = await call('$write', fd, pos, data);
      if (!Number.isSafeInteger(written) || written <= 0 || written > data.byteLength) {
        throw new Error('Invalid byte count from provider write');
      }
      pos += written;
    }
  } finally {
    await call('$close', fd);
  }
}

export function providerFiles(ext) {
  const capabilities = new Map();
  const api = ext.ExtHostFileSystem;
  async function writable(handle, uri) {
    const caps = capabilities.get(handle);
    if (!(caps & Capabilities.FileReadWrite) || (caps & Capabilities.Readonly)) return false;
    const stat = await api.$stat(handle, uri);
    return !(stat.permissions & (FilePermission.Readonly | FilePermission.Locked));
  }

  async function read(handle, uri) {
    if (!(capabilities.get(handle) & Capabilities.FileOpenReadWriteClose)) {
      const data = await api.$readFile(handle, uri);
      checkSize(data);
      return data;
    }
    const fd = await api.$open(handle, uri, { create: false });
    try {
      const parts = [];
      let pos = 0;
      while (parts.length < maxChunks) {
        const chunk = await api.$read(handle, fd, pos, Math.min(chunkSize, limit - pos + 1));
        if (!chunk.byteLength) return VSBuffer.concat(parts, pos);
        pos += chunk.byteLength;
        if (pos > limit) throw new Error('Provider file exceeds 16 MiB');
        parts.push(chunk);
      }
      throw new Error('Too many partial provider reads');
    } finally {
      await api.$close(handle, fd);
    }
  }

  async function load(handle, uri) {
    const canWrite = await writable(handle, uri);
    const data = await read(handle, uri);
    // Keep a private snapshot. Some in-memory providers reuse their buffers.
    const original = Buffer.from(data.buffer);
    const { text, encoding } = decodeText(original);
    const bom = encoding || original.subarray(0, 3).equals(Buffer.from([0xef, 0xbb, 0xbf]));
    return { handle, original, text, crlf: text.includes('\r\n'), encoding: encoding ?? (bom ? 'utf8bom' : 'utf8'), writable: canWrite };
  }

  async function write(doc, current) {
    const { file, uri, text, crlf } = doc;
    if (!file?.writable || !(await writable(file.handle, uri))) throw new Error('Provider file is read-only.');
    const utf16 = file.encoding.startsWith('utf16');
    const bytes = Buffer.from((file.encoding === 'utf8' ? '' : '\uFEFF') + text, utf16 ? 'utf16le' : 'utf8');
    if (file.encoding === 'utf16be') bytes.swap16();
    checkSize(bytes);
    const disk = await read(file.handle, uri);
    if (!file.original.equals(disk.buffer)) {
      throw new Error('The provider file changed outside the editor. Revert or save a copy to keep both versions.');
    }
    if (!current() || !capabilities.has(file.handle)) throw new Error('The editor or provider changed during save.');
    await api.$writeFile(file.handle, uri, VSBuffer.wrap(bytes), { create: false, overwrite: true });
    file.original = bytes;
    file.text = text;
    file.crlf = crlf;
  }
  return { capabilities, load, write };
}
