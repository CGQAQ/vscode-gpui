// The part of the detect-indent package that notebooks use: the indentation
// that most lines of a text add to the line before.
function steps(text, single) {
  const found = new Map();
  let size = 0, kind, step;
  for (const line of text.split('\n')) {
    if (!line) continue;
    const blank = /^(?: +|\t+)/.exec(line)?.[0];
    if (!blank) {
      size = 0;
      kind = undefined;
      continue;
    }
    // One space is often alignment. It only counts if there is nothing else.
    if (!single && blank === ' ') continue;
    if (blank[0] !== kind) size = 0;
    kind = blank[0];
    const change = Math.abs(blank.length - size);
    size = blank.length;
    if (change) step = kind.repeat(change);
    const entry = found.get(step) ?? { used: 0, kept: 0 };
    entry.used++;
    if (!change) entry.kept++;
    found.set(step, entry);
  }
  return found;
}

export default function detectIndent(text) {
  let found = steps(text, false);
  if (!found.size) found = steps(text, true);
  let indent = '', best = { used: 0, kept: 0 };
  for (const [step, entry] of found) {
    if (entry.used > best.used || (entry.used === best.used && entry.kept > best.kept)) {
      best = entry;
      indent = step;
    }
  }
  return { indent };
}
