// The cookies of a request, like the package "cookie". Nothing here sets one.
export function parse(text) {
  const values = {};
  for (const part of text.split(';')) {
    const [, name, value] = /^\s*([^=]+?)\s*=\s*"?(.*?)"?\s*$/.exec(part) ?? [];
    if (!name || Object.hasOwn(values, name)) continue;
    try { values[name] = decodeURIComponent(value); } catch { values[name] = value; }
  }
  return values;
}

export function serialize() { throw new Error('Cookies are only read'); }
