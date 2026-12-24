const looks = new Map([['**', 'bold'], ['__', 'italic'], ['``', 'code']]);

/** Bold, slanted and code texts, marked as in the descriptions of VS Code. */
export function marked(text) {
  const found = [];
  let look, start = 0;
  const add = (end, next) => {
    if (end > start) found.push({ text: text.slice(start, end), look });
    look = next;
  };
  for (const match of text.matchAll(/\*\*|__|``/g)) {
    const kind = looks.get(match[0]);
    // Without its end, a mark is ordinary text.
    if (look ? look !== kind : text.indexOf(match[0], match.index + 2) < 0) continue;
    add(match.index, look ? undefined : kind);
    start = match.index + 2;
  }
  add(text.length);
  return found;
}
