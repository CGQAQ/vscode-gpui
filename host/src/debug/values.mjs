// The values that the window shows below scopes and watched expressions.
import { isChanged } from './changes.mjs';

/** So many values of a long list come at once. */
const PART = 100;
/** An adapter that knows nothing about parts can send very many. */
const LIMIT = 10_000;
/** The numbers of an adapter end before this one. */
const FIRST = 2 ** 31;

const own = { kind: 'virtual', attributes: ['readOnly'] };

/** A line instead of a value. */
export const remark = value => ({ name: '', value, variablesReference: 0, presentationHint: own, failed: true });

/** The part of a debug adapter's answer that has room in the window. */
export function visibleValues(variables) {
  const all = (variables ?? []).filter(Boolean), left = all.length - LIMIT;
  if (left <= 0) return all;
  return [...all.slice(0, LIMIT), { ...remark(`There are ${left.toLocaleString('en')} more values.`), failed: false }];
}

export const isReadOnly = hint => !!hint?.attributes?.includes('readOnly') || !!hint?.lazy;

/** The number of the place that a value names, such as that of a function. */
export const placeOf = value => value.valueLocationReference > 0 ? value.valueLocationReference : undefined;

/** What the window needs to know about a value, besides its name. Escape sequences can be styles. */
export function describe(value, isStyled = false) {
  const { lazy: isLazy, kind, visibility } = value.presentationHint ?? {}, lazy = !!isLazy;
  const text = String(value.value ?? value.result ?? '');
  return {
    value: text,
    // The children of a lazy value are only the way to the real one.
    reference: lazy ? 0 : value.part || value.variablesReference || 0,
    type: typeof value.type === 'string' && value.type ? value.type : undefined,
    evaluateName: typeof value.evaluateName === 'string' && value.evaluateName ? value.evaluateName : undefined,
    lazy: lazy || undefined,
    memory: typeof value.memoryReference === 'string' && value.memoryReference ? value.memoryReference : undefined,
    ...(placeOf(value) && { location: placeOf(value) }),
    ...(value.failed && { failed: true }),
    ...(isChanged(value) && { changed: true }),
    ...(isStyled && text.includes('\x1b') && { styled: true }),
    // The debugger or the language has made it, and not the program.
    ...(value.name && (kind === 'virtual' || visibility === 'internal') && { quiet: true }),
  };
}

/** Ask for the real value behind a lazy one. It is the only child. */
export async function resolveLazy(request, value) {
  if (!value.presentationHint?.lazy || !value.variablesReference) return value;
  const { variables } = await request('variables', { variablesReference: value.variablesReference });
  if (variables?.length !== 1) return value;
  // The name in the program always comes from the answer, also when it has none.
  const { name: _, evaluateName, ...real } = variables[0];
  return { ...value, presentationHint: undefined, ...real, evaluateName };
}

/**
 * What is inside of values. An adapter says how many values a long list has.
 * The list then comes in parts of a hundred, or a hundred parts of that, and
 * so on, as in Code - OSS. A part is a value with a number of our own.
 */
export class Lists {
  #ask;
  #lists = new Map();
  #last = FIRST;

  constructor(ask) { this.#ask = ask; }

  clear() { this.#lists.clear(); }

  /** The number that the adapter knows. */
  own(reference) { return this.#lists.get(reference)?.of ?? reference; }

  learn(values) {
    for (const { part, variablesReference: of, namedVariables: named, indexedVariables: count } of values) {
      if (part || !(of > 0)) continue;
      if (count > 0) this.#lists.set(of, { of, start: 0, named, count });
      else this.#lists.delete(of);
    }
    return values;
  }

  async inside(reference, ask = this.#ask) {
    const list = this.#lists.get(reference);
    const get = async range => {
      const answer = await ask('variables', { variablesReference: list?.of ?? reference, ...range });
      return Array.isArray(answer?.variables) ? answer.variables : [];
    };
    if (!list) return this.learn(visibleValues(await get()));
    const found = list.named ? visibleValues(await get({ filter: 'named' })) : [];
    let size = PART;
    while (list.count > size * PART) size *= PART;
    if (list.count <= size) {
      found.push(...visibleValues(await get({ filter: 'indexed', start: list.start, count: list.count })));
      return this.learn(found);
    }
    for (let at = 0; at < list.count; at += size) {
      const start = list.start + at, count = Math.min(size, list.count - at), part = ++this.#last;
      this.#lists.set(part, { of: list.of, start, count });
      found.push({ name: `[${start}..${start + count - 1}]`, value: '', variablesReference: list.of, part, presentationHint: own });
    }
    return this.learn(found);
  }
}
