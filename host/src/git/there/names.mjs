// The window knows its folders by the names that somebody has opened. Git and
// the system tell the real ones, which are others when a link is on the way.
import { realpath } from 'node:fs/promises';
import { basename, dirname, sep } from 'node:path';

const plain = path => path.replace(/^[a-z]:/i, drive => drive.toLowerCase());
const real = path => realpath(path).then(plain, () => undefined);

/** The nearest folder above that has another name than the system says. */
async function other(name) {
  name = plain(name);
  let place = await real(name);
  if (place === undefined || place === name) return;
  while (basename(name) === basename(place) && dirname(name) !== name && await real(dirname(name)) === dirname(place)) {
    name = dirname(name);
    place = dirname(place);
  }
  return { name, place };
}

/** Returns what turns a real path into the one of the window. */
export async function createNames(folders) {
  const others = (await Promise.all(folders.map(other))).filter(Boolean).sort((a, b) => b.place.length - a.place.length);
  const inside = path => path.endsWith(sep) ? path : path + sep;
  return path => {
    path = plain(path);
    const found = others.find(({ place }) => path === place || path.startsWith(inside(place)));
    if (!found) return path;
    const rest = path.slice(inside(found.place).length);
    return rest ? inside(found.name) + rest : found.name;
  };
}
