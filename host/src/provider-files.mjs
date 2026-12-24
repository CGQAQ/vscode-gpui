import { FilePermission, FileSystemProviderCapabilities as Capabilities } from 'vs/platform/files/common/files.js';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { detectEncodingByBOMFromBuffer, toNodeEncoding } from 'vs/workbench/services/textfile/common/encoding.js';
import { importAMDNodeModule } from './codec-loader.mjs';
import { decodeText, evenLines, openEncoding } from './text-encoding.mjs';

const limit = 16 * 1024 * 1024;
const checkSize = bytes => {
  if (bytes.byteLength > limit) throw new Error('Provider file exceeds 16 MiB');
};

// The proposed fsChunks capability permits short reads. Bound both the wire
// buffers and the number of retries from a broken provider.
const chunkSize = 64 * 1024;
const maxChunks = 4096;

const codecs = () => importAMDNodeModule('@vscode/iconv-lite-umd');
const marked = encoding => encoding === 'utf8bom' || encoding.startsWith('utf16');

async function decode(bytes, encoding) {
  if (openEncoding(encoding)) return decodeText(bytes, encoding, encoding).text;
  const text = (await codecs()).decode(bytes, toNodeEncoding(encoding));
  if (text.includes('\0')) throw new Error('Binary file');
  return text;
}

async function encode(text, encoding) {
  if (encoding === 'utf8' || marked(encoding)) {
    const bytes = Buffer.from((marked(encoding) ? '\uFEFF' : '') + text, encoding.startsWith('utf16') ? 'utf16le' : 'utf8');
    return encoding === 'utf16be' ? bytes.swap16() : bytes;
  }
  const codec = await codecs(), id = toNodeEncoding(encoding), bytes = codec.encode(text, id);
  if (codec.decode(bytes, id) !== text) throw new Error('The encoding ' + encoding + ' does not have all characters of this text.');
  return bytes;
}

export function providerFiles(ext, encodingOf) {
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

  async function load(handle, uri, requested) {
    const canWrite = await writable(handle, uri);
    const data = await read(handle, uri);
    // Keep a private snapshot. Some in-memory providers reuse their buffers.
    const original = Buffer.from(data.buffer);
    const encoding = await encodingOf(uri, requested, detectEncodingByBOMFromBuffer(VSBuffer.wrap(original), original.length) ?? undefined);
    return { handle, original, requested, encoding, writable: canWrite, ...evenLines(await decode(original, encoding)) };
  }

  async function write(doc, current) {
    const { file, uri, text, crlf } = doc;
    if (!file?.writable || !(await writable(file.handle, uri))) throw new Error('Provider file is read-only.');
    const bytes = await encode(text, file.encoding);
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
