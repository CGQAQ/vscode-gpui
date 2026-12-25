// Which extensions a window with a folder of another computer has, and on
// which side they run. An extension can be installed on both.
import { extensionKinds } from '../apart/places.mjs';
import { supports } from '../restricted.mjs';

const list = value => Array.isArray(value) ? value : value === undefined ? [] : [value];
const needs = ({ description }) => list(description.extensionDependencies).filter(id => typeof id === 'string').map(id => id.toLowerCase());
const runs = ({ main, browser }) => !!(main || browser);

// What an extension without code adds to the window can still belong to the
// other side. Everything else, such as a theme, belongs here.
const onlyThere = ['debuggers', 'jsonValidation', 'jsonValidationRegistry', 'terminal', 'terminalQuickFixes'];
const some = value => Array.isArray(value) && value.length > 0;

/** Where a new extension belongs, `here` or `there`. `wish` is what the user has set for it. */
export function sideOf(manifest, wish) {
  const named = list(wish ?? manifest.extensionKind);
  if (named.length || runs(manifest)) return extensionKinds({ ...manifest, extensionKind: named })[0] === 'ui' ? 'here' : 'there';
  if (some(manifest.extensionPack) || some(manifest.extensionDependencies)) return 'there';
  return onlyThere.some(name => Object.hasOwn(manifest.contributes ?? {}, name)) ? 'there' : 'here';
}

/** Both sides need the texts of a language. */
export const isBoth = manifest => some(manifest.contributes?.localizations);

/** Whether an extension says that it knows such computers. One can lie behind another, as in `box+a@ssh+b`. */
function reaches({ activationEvents }, authority) {
  return Array.isArray(activationEvents) && authority.split(/@|%40/).some(part =>
    activationEvents.includes('onResolveRemoteAuthority:' + part.split('+', 1)[0]));
}

/**
 * `items` are the extensions of both sides, and those with `far` are over
 * there. `kinds` is what the user wants for some of them. The result has one
 * item for each ID, and why it is off: `remote` if it is missing over there,
 * `local` if it is missing here, `trust`, or `dependency`. Without `off`, it
 * runs on the side of its item. `text` says what the user should know.
 * `added` are IDs of our own extensions that run over there.
 */
export function choose(items, { authority, support = {}, kinds = {}, trusted = false, added = [] }) {
  const sides = new Map();
  for (const item of items) {
    const id = item.info.id.toLowerCase(), both = sides.get(id) ?? sides.set(id, {}).get(id);
    both[item.far ? 'far' : 'here'] ??= item;
  }
  // These connect to the other computer, so nothing works before they do.
  const first = new Set([...sides].filter(([, { here }]) => here && reaches(here.description, authority)).map(([id]) => id));
  for (const id of first) if (sides.get(id)?.here) for (const other of needs(sides.get(id).here)) first.add(other);

  const wishes = new Map(Object.entries(kinds).map(([id, kind]) => [id.toLowerCase(), list(kind)]));
  const found = new Map();
  for (const [id, { here, far }] of sides) {
    if (here && (first.has(id) || !runs(here.description))) { found.set(id, { item: here }); continue; }
    if (far && !runs(far.description)) { found.set(id, { item: far }); continue; }
    const wanted = extensionKinds({ ...(far ?? here).description, ...wishes.has(id) && { extensionKind: wishes.get(id) } });
    const item = wanted.map(kind => kind === 'workspace' ? far : here).find(Boolean);
    if (!item) { found.set(id, { item: here ?? far, off: here ? 'remote' : 'local' }); continue; }
    const { description, label } = item;
    // What comes with the server or the app has been read by those who made it.
    const level = trusted || supports(description, support);
    const said = level !== true && description.capabilities?.untrustedWorkspaces?.description;
    const text = typeof said === 'string' ? label(said).slice(0, 1000) : undefined;
    found.set(id, { item, ...level === false && { off: 'trust' }, ...level !== true && { text } });
  }

  // One that waits for another has to wait for ever without it.
  for (let changed = true; changed;) {
    changed = false;
    for (const [id, one] of found) {
      const by = !one.off && !first.has(id) && runs(one.item.description) ? needs(one.item).find(other =>
        !(one.item.far && added.includes(other)) && (!found.has(other) || found.get(other).off)) : undefined;
      if (!by) continue;
      found.set(id, { item: one.item, off: 'dependency', by });
      changed = true;
    }
  }
  return found;
}
