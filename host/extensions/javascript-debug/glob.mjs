// Patterns for files, such as `**/node_modules/**`. The last one that fits
// decides, and one with `!` takes files out again.

const plain = text => text.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&');

/** The source of a regular expression. `letter` turns each other character into its own. */
export function expression(glob, letter = plain) {
  let text = '', depth = 0;
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === '*') {
      if (glob[i + 1] !== '*') {
        text += '[^/]*';
        continue;
      }
      while (glob[i + 1] === '*') i++;
      if (glob[i + 1] === '/') {
        i++;
        text += '(?:.*/)?';
      } else text += '.*';
    } else if (c === '?') text += '[^/]';
    else if (c === '{' && glob.includes('}', i)) { depth++; text += '(?:'; }
    else if (c === '}' && depth) { depth--; text += ')'; }
    else if (c === ',' && depth) text += '|';
    // `*.(m|c|)js`, as in launch files that VS Code writes.
    else if (c === '(' && glob.includes(')', i)) {
      const end = glob.indexOf(')', i);
      text += '(?:' + glob.slice(i + 1, end).split('|').map(part => [...part].map(letter).join('')).join('|') + ')';
      i = end;
    } else if (c === '[' && glob.includes(']', i)) {
      const end = glob.indexOf(']', i);
      text += '[' + glob.slice(i + 1, end).replace(/^!/, '^').replace(/\\/g, '\\\\') + ']';
      i = end;
    } else text += letter(c);
  }
  return text;
}

/** A path as patterns have it. */
export const slashes = path => path.replaceAll('\\', '/');

/** Whether a path fits a list of patterns. */
export function matcher(globs, { caseless = process.platform !== 'linux' } = {}) {
  const rules = globs.filter(glob => typeof glob === 'string').map(glob => {
    const not = glob.startsWith('!');
    const regex = new RegExp('^' + expression(slashes(not ? glob.slice(1) : glob)) + '$', caseless ? 'i' : '');
    return { not, regex };
  });
  return path => {
    const name = slashes(path);
    return rules.reduce((fits, { not, regex }) => regex.test(name) ? !not : fits, false);
  };
}
