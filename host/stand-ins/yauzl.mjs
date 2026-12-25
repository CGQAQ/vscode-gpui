// Reads ZIP files for the test server, like the package "yauzl". It takes the
// whole archive at once, because those of the tests are small.
import { EventEmitter } from 'node:events';
import { readFile } from 'node:fs/promises';
import { Readable } from 'node:stream';
import { inflateRawSync } from 'node:zlib';

const END = 0x06054b50, ENTRY = 0x02014b50;

function entriesOf(bytes) {
  let end = bytes.length - 22;
  while (end >= 0 && bytes.readUInt32LE(end) !== END) end--;
  if (end < 0) throw new Error('end of central directory record signature not found');
  const entries = [];
  for (let at = bytes.readUInt32LE(end + 16), left = bytes.readUInt16LE(end + 10); left; left--) {
    if (bytes.readUInt32LE(at) !== ENTRY) throw new Error('invalid central directory file header signature');
    const [name, extra, comment] = [28, 30, 32].map(place => bytes.readUInt16LE(at + place));
    entries.push({
      fileName: bytes.toString('utf8', at + 46, at + 46 + name), method: bytes.readUInt16LE(at + 10), compressedSize: bytes.readUInt32LE(at + 20),
      uncompressedSize: bytes.readUInt32LE(at + 24), externalFileAttributes: bytes.readUInt32LE(at + 38), offset: bytes.readUInt32LE(at + 42),
    });
    at += 46 + name + extra + comment;
  }
  return entries;
}

class ZipFile extends EventEmitter {
  constructor(bytes) {
    super();
    this.bytes = bytes;
    this.entries = entriesOf(bytes);
    this.entryCount = this.entries.length;
  }
  readEntry() {
    const entry = this.entries.shift();
    setImmediate(() => {
      if (entry) return this.emit('entry', entry);
      this.emit('end');
      this.close();
    });
  }
  openReadStream({ method, offset, compressedSize }, done) {
    const from = offset + 30 + this.bytes.readUInt16LE(offset + 26) + this.bytes.readUInt16LE(offset + 28);
    const part = this.bytes.subarray(from, from + compressedSize);
    done(null, Readable.from([method ? inflateRawSync(part) : part]));
  }
  close() { setImmediate(() => this.emit('close')); }
}

export function open(path, options, done) {
  readFile(path).then(bytes => new ZipFile(bytes)).then(file => {
    done(null, file);
    if (options?.lazyEntries) return;
    // Nobody asks for the entries then.
    file.on('entry', () => file.readEntry());
    file.readEntry();
  }, done);
}
