// Commands that open a file or a comparison get to know how someone clicked
// in the list. Options of the command itself come first.
const places = new Map([['_workbench.open', 1], ['_workbench.diff', 3]]);

export const opensEditor = id => places.has(id);

/** `side` opens a group beside the others. */
export function withClick({ id, arguments: args = [] }, { side, ...options }) {
  const place = places.get(id);
  if (place === undefined) return args;
  const [column, own] = Array.isArray(args[place]) ? args[place] : [args[place]?.position, args[place]];
  args = [...args];
  args[place] = [side ? -2 : column, { ...options, ...own }];
  return args;
}
