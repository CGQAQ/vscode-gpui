// Files of extensions on another computer for the pages of outputs. Each output
// has a page of its own, and all of them ask for the same files.
const MOST = 64 * 1024 * 1024;

export function createPageFiles(files, most = MOST) {
  const kept = new Map(), reading = new Map();
  let size = 0;

  function keep(key, file) {
    size += file.data.length - (kept.get(key)?.data.length ?? 0);
    kept.delete(key);
    kept.set(key, file);
    // The first ones are those that nobody asked for the longest.
    for (const [old, { data }] of kept) {
      if (size <= most) break;
      kept.delete(old);
      size -= data.length;
    }
  }

  async function read(uri, key) {
    const { mtime, size: length } = await files().stat(uri), last = kept.get(key);
    if (last && last.mtime === mtime && last.length === length) {
      keep(key, last);
      return last.data;
    }
    const data = Buffer.from((await files().readFile(uri)).value.buffer).toString('base64');
    keep(key, { mtime, length, data });
    return data;
  }

  /** A file as base64. */
  return uri => {
    const key = uri.toString();
    if (!reading.has(key)) reading.set(key, read(uri, key).finally(() => reading.delete(key)));
    return reading.get(key);
  };
}
