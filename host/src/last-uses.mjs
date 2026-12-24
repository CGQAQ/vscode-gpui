// Where a program uses its variables last, for the values at the ends of lines.
const maxLines = 5000, maxLine = 10_000;
const pythonBlock = /^(\s*)(?:async\s+)?(?:def|class)\s+\w/;
const bracedBlock = /\b(?:function|class)\b|=>|\b(?!(?:if|for|while|switch|catch|with)\b)\w+\s*\([^)]*\)\s*\{/;

/** The comments and texts of a program, with other characters in their place. */
export function withoutTexts(text, { line, block } = {}) {
  let result = '', at = 0;
  const blank = end => {
    result += text.slice(at, end).replace(/[^\r\n]/g, '\0');
    at = end;
  };
  while (at < text.length) {
    const lineEnd = (text.indexOf('\n', at) + 1 || text.length + 1) - 1;
    if (block && text.startsWith(block[0], at)) {
      const end = text.indexOf(block[1], at + block[0].length);
      blank(end === -1 ? text.length : end + block[1].length);
    } else if (line && text.startsWith(line, at)) {
      blank(lineEnd);
    } else if (/["'`]/.test(text[at])) {
      const quote = text[at], long = quote.repeat(3);
      const wide = text.startsWith(long, at) ? long : quote;
      let end = at + wide.length;
      const limit = wide === long || quote === '`' ? text.length : lineEnd;
      while (end < limit && !text.startsWith(wide, end)) end += text[end] === '\\' ? 2 : 1;
      // One without an end is no quote, as in a word.
      if (end < limit) blank(end + wide.length);
      else result += text[at++];
    } else result += text[at++];
  }
  return result;
}

/** The lines of functions and classes. Their variables are others. */
export function insideBlocks(lines, python) {
  const inside = new Set();
  let start, depth = 0;
  for (const [index, line] of lines.entries()) {
    if (python) {
      const indent = line.search(/\S/);
      if (start !== undefined && indent !== -1 && indent <= start && line[indent] !== ')') start = undefined;
      const [, space] = start === undefined && pythonBlock.exec(line) || [];
      if (space !== undefined) start = space.length;
      if (start !== undefined) inside.add(index);
      continue;
    }
    let touched = start !== undefined;
    const opens = line.includes('{') && bracedBlock.test(line);
    for (const letter of line) {
      if (letter === '{') {
        if (start === undefined && opens) {
          start = depth;
          touched = true;
        }
        depth++;
      } else if (letter === '}' && --depth === start) start = undefined;
    }
    if (touched) inside.add(index);
  }
  return inside;
}

/** Each variable at the last line that has its name. */
export function lastUses(text, variables, comments, python) {
  const split = text => text.split(/\r?\n/);
  const all = split(text);
  if (all.length > maxLines || all.some(line => line.length > maxLine)) return [];
  const lines = split(withoutTexts(text, comments));
  const skipped = insideBlocks(lines, python);
  const found = new Map();
  for (let index = lines.length; index--;) {
    if (skipped.has(index)) continue;
    for (const match of lines[index].matchAll(/[$_\p{ID_Start}][$\u200c\u200d\p{ID_Continue}]*/gu)) {
      const last = found.get(match[0]);
      if (!last) found.set(match[0], { line: index + 1, column: match.index + 1 });
    }
  }
  const seen = new Set();
  return variables.filter(({ name }) => found.has(name) && !seen.has(name) && seen.add(name))
    .map(({ name, value }) => ({ ...found.get(name), text: `${name} = ${value}` }));
}
