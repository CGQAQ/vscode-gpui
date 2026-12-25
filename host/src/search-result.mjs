// The lines above that count when a file with results is long.
const most = 1000;

/**
 * The lines of a Search Editor that some of its colors depend on. A file begins
 * with its name at the start of a line, and needs nothing that is above it.
 * `rows` moves the answer for this part back to its place.
 */
export function partOfResults(text, first, last) {
  const lines = text.split(/\r\n?|\n/);
  let name = Math.min(first, lines.length - 1);
  while (name > 0 && !/^\S/.test(lines[name])) --name;
  const from = Math.max(name, first - most);
  // The name says which language it is.
  const head = from > name ? [lines[name]] : [];
  return {
    text: [...head, ...lines.slice(from, last + 1)].join('\n'),
    rows: rows => rows && [...Array(from).fill([]), ...rows.slice(head.length)],
  };
}
