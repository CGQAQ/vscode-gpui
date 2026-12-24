// A condition in `when` can ask for what only the window knows, such as an
// open list of suggestions. For keys that part stays open: the window decides
// it when the key is pressed. Everything else is decided here.
import { ContextKeyExprType as T } from 'vs/platform/contextkey/common/contextkey.js';

const names = {
  [T.Equals]: 'equal', [T.NotEquals]: 'unequal', [T.Greater]: 'above', [T.GreaterEquals]: 'atLeast',
  [T.Smaller]: 'below', [T.SmallerEquals]: 'atMost', [T.In]: 'among', [T.NotIn]: 'outside',
};
const listed = value => Array.isArray(value) ? value.map(String) : value && typeof value === 'object' ? Object.keys(value) : [];

/** True, false, or what is left. `known` says whether a name has its value here, `getValue` gives it. */
export function openPart(expr, context) {
  const { known, getValue } = context;
  const all = expr.type === T.And;
  if (all || expr.type === T.Or) {
    const left = [];
    for (const part of expr.expr) {
      const value = openPart(part, context);
      if (value === !all) return value;
      if (value !== all) left.push(value);
    }
    return !left.length ? all : left.length === 1 ? left[0] : { [all ? 'all' : 'any']: left };
  }
  const { key } = expr;
  switch (expr.type) {
    case T.True: return true;
    case T.False: return false;
    case T.Defined: return known(key) ? expr.evaluate(context) : { is: key };
    case T.Not: return known(key) ? expr.evaluate(context) : { not: key };
    case T.Regex: case T.NotRegex: {
      const [name] = expr.keys();
      if (known(name)) return expr.evaluate(context);
      const regexp = expr.type === T.Regex ? expr.regexp : expr._actual.regexp;
      if (!regexp) return expr.type === T.NotRegex;
      return { [expr.type === T.Regex ? 'like' : 'unlike']: [name, regexp.source, regexp.flags] };
    }
    case T.In: case T.NotIn: {
      const [name, list] = expr.keys();
      if (known(name)) return expr.evaluate(context);
      return { [names[expr.type]]: [name, listed(getValue(list))] };
    }
    default: {
      const [name] = expr.keys();
      if (known(name)) return expr.evaluate(context);
      if (![T.Equals, T.NotEquals].includes(expr.type) && typeof expr.value !== 'number') return false;
      return { [names[expr.type]]: [name, expr.value] };
    }
  }
}

/**
 * Decides a condition for each state of the editor. `enabled` has a bit for
 * each state in which it holds, `open` has what is left for the others.
 */
export function openBits(expr, contexts) {
  if (!expr) return { enabled: 0xffffffff };
  let enabled = 0;
  const open = new Map();
  for (const [i, context] of contexts.entries()) {
    const left = openPart(expr, context);
    if (left === true) enabled |= 1 << i;
    else if (left) {
      const key = JSON.stringify(left);
      if (!open.has(key)) open.set(key, [0, left]);
      open.get(key)[0] |= 1 << i;
    }
  }
  return { enabled: enabled >>> 0, open: open.size ? [...open.values()].map(([bits, left]) => [bits >>> 0, left]) : undefined };
}
