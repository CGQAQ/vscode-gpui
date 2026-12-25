/**
 * What the app writes: lines of JSON, each followed by as many bytes as its
 * `bytes` says. Nothing may be asked for twice at once.
 */
export function createInput(stream) {
  const chunks = stream[Symbol.asyncIterator]();
  let parts = [], length = 0;
  async function more() {
    const { value, done } = await chunks.next();
    if (done) return false;
    parts.push(value);
    length += value.length;
    return true;
  }
  /** The first bytes of what is there. */
  function cut(count) {
    const all = parts.length === 1 ? parts[0] : Buffer.concat(parts);
    parts = count < all.length ? [all.subarray(count)] : [];
    length -= count;
    return all.subarray(0, count);
  }
  async function line() {
    for (let seen = 0;;) {
      const end = parts.slice(seen).findIndex(part => part.includes(10));
      if (end >= 0) {
        const before = parts.slice(0, seen + end).reduce((sum, part) => sum + part.length, 0);
        return cut(before + parts[seen + end].indexOf(10) + 1).toString();
      }
      seen = parts.length;
      if (!await more()) return;
    }
  }
  /** The next message, or nothing at the end. */
  return async function next() {
    const text = await line();
    if (text === undefined) return;
    const message = JSON.parse(text);
    if (message.bytes === undefined) return message;
    while (length < message.bytes) if (!await more()) return;
    return { ...message, content: cut(message.bytes) };
  };
}
