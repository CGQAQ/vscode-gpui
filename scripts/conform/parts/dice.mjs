// The same numbers each time, for cases that nobody wrote by hand.
export function dice(seed) {
  return most => { seed = Math.imul(seed ^ (seed >>> 15), 0x2c1b3c6d) + 0x9e3779b9 | 0; return ((seed ^ (seed >>> 13)) >>> 0) % most; };
}

/** `NAME=FROM,COUNT` in the environment makes other cases for a longer look. */
export const some = (name, usual) => {
  const [from, count] = (process.env[name] ?? usual).split(',').map(Number);
  return Array.from({ length: count }, (_, index) => from + index);
};
