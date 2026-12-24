// Conditions of VS Code and of GPUI with three answers: true, false, and
// undefined for what a place alone does not decide.
const and = (a, b) => a === false || b === false ? false : a === undefined || b === undefined ? undefined : true;
const or = (a, b) => a === true || b === true ? true : a === undefined || b === undefined ? undefined : false;
const not = a => a === undefined ? undefined : !a;

const token = /\s*(&&|\|\||!=|==|=~|>=|<=|[!()<>]|'(?:[^'\\]|\\.)*'|\/(?:[^/\\]|\\.)*\/[a-z]*|[^\s!()<>=&|']+)/y;

export function tokens(text) {
  const all = [];
  token.lastIndex = 0;
  for (let match; token.lastIndex < text.trimEnd().length && (match = token.exec(text)); ) all.push(match[1]);
  return all;
}

/** Reads `a && (b || c)`. `atom` reads one term from the list of tokens. */
function parse(text, atom) {
  const all = tokens(text);
  const next = () => all.shift();
  const any = () => { let value = both(); while (all[0] === '||') { next(); value = or(value, both()); } return value; };
  const both = () => { let value = one(); while (all[0] === '&&') { next(); value = and(value, one()); } return value; };
  const one = () => {
    if (all[0] === '!') { next(); return not(one()); }
    if (all[0] === '(') { next(); const value = any(); if (next() !== ')') throw new Error('No ) in ' + text); return value; }
    return atom(all);
  };
  const value = any();
  if (all.length) throw new Error(`${all.join(' ')} is left of ${text}`);
  return value;
}

/** Whether a condition of VS Code holds. `value(name)` is undefined for what is not known. */
export function holds(when, value) {
  if (!when) return true;
  return parse(when, all => {
    const name = all.shift();
    if (name === 'true' || name === 'false') return name === 'true';
    const known = value(name);
    if (/^(==|!=|=~|>=|<=|[<>])$/.test(all[0])) {
      const sign = all.shift();
      let wanted = all.shift().replace(/^'(.*)'$/, '$1');
      if (known === undefined) return undefined;
      if (sign === '=~') { const [, source, flags] = /^\/(.*)\/([a-z]*)$/.exec(wanted); return new RegExp(source, flags).test(known); }
      if (sign === '==') return String(known) === wanted;
      if (sign === '!=') return String(known) !== wanted;
      return sign === '>' ? known > +wanted : sign === '<' ? known < +wanted : sign === '>=' ? known >= +wanted : known <= +wanted;
    }
    if (all[0] === 'in' || all[0] === 'not' && all[1] === 'in') {
      const no = all.shift() === 'not';
      if (no) all.shift();
      const list = value(all.shift());
      if (known === undefined || list === undefined) return undefined;
      return [].concat(list).includes(known) !== no;
    }
    return known === undefined ? undefined : !!known;
  });
}

/** Whether a key of GPUI works inside these elements, from the outer to the inner one. */
export function reaches(context, elements) {
  if (!context) return true;
  // `A > B`: B is somewhere inside A.
  if (context.includes('>') && !context.includes('(')) {
    let at = -1;
    return context.split(/\s*>\s*/).every(part => (at = elements.findIndex((element, i) => i > at && reaches(part, [element]))) >= 0);
  }
  const pairs = [];
  const text = context.replace(/\(([^()]+>[^()]+)\)/g, (_, pair) => { pairs.push(pair); return '#' + (pairs.length - 1); });
  const holdsIn = element => parse(text, all => {
    const name = all.shift();
    // A pair or a word with ! asks for all elements.
    return name[0] === '#' ? reaches(pairs[name.slice(1)], elements) : [].concat(element).includes(name);
  });
  if (!text.includes('!')) return elements.some(holdsIn) || text.includes('#') && holdsIn([]);
  return holdsIn(elements.flat());
}
