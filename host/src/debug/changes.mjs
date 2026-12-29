// Which values are others than when the program stopped before.
import { hash } from 'node:crypto';

/** So many values are remembered. */
const MOST = 50_000;
/** Of a longer text its hash is enough. */
const LONG = 64;

const changed = Symbol('changed');

/** Whether a value is another one than the last time. */
export const isChanged = value => value[changed] === true;

/** A value is known by the names that lead to it, as in Code - OSS. The numbers of values are new with each stop. */
export class Changes {
  #last = new Map();
  #paths = new Map();

  /** The numbers of values mean something else from here on. */
  begin() { this.#paths.clear(); }

  name(reference, path) {
    if (reference > 0 && !this.#paths.has(reference)) this.#paths.set(reference, path);
  }

  look(path, value) {
    const all = String(value.value ?? value.result ?? '');
    const text = all.length > LONG ? hash('sha256', all) : all, before = this.#last.get(path);
    // The ones that nobody has looked at for the longest time go first.
    this.#last.delete(path);
    this.#last.set(path, text);
    if (this.#last.size > MOST) this.#last.delete(this.#last.keys().next().value);
    this.name(value.part ?? value.variablesReference, path);
    return before && before !== text ? { ...value, [changed]: true } : value;
  }

  /** The values inside of another one. Two of them can have the same name. */
  inside(reference, values) {
    const above = this.#paths.get(reference) ?? '', counts = new Map();
    return values.map(value => {
      const count = counts.get(value.name) ?? 0;
      counts.set(value.name, count + 1);
      return this.look([above, value.name, count].join('\0'), value);
    });
  }
}
