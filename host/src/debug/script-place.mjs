// Where a script belongs in the tree of loaded scripts.
import { homedir } from 'node:os';

const HOST = /^([a-z][a-z\d+.-]*:\/\/[^/]*)\/(.*)$/i;
const LAST = 1000;

function decoded(path) {
  try {
    return decodeURI(path);
  } catch {
    return path;
  }
}

/**
 * The folders around a source and its name, as the list of loaded scripts
 * shows them. Folders of the workspace come first and `<…>` last.
 */
export function placeOf(path, folders, computer, home = computer.far || computer.provided ? undefined : homedir()) {
  const { isAbsolute, relative } = computer.paths;
  const [, host, rest] = HOST.exec(path) ?? [];
  if (host) return { parts: [host, ...decoded(rest).split('/')], rank: LAST - 1 };
  let text = path, root;
  if (isAbsolute(path)) {
    const inside = folder => {
      const place = relative(folder, path);
      return place && !place.startsWith('..') && !isAbsolute(place) ? place : undefined;
    };
    const known = folders.map(({ uri }, index) => ({ index, place: inside(computer.path(uri)) })).filter(({ place }) => place)
      .sort((a, b) => a.place.length - b.place.length)[0];
    if (known) {
      root = folders.length > 1 ? known.index : undefined;
      text = known.place;
    } else if (computer.platform === 'win32') {
      text = path.replace(/^[a-z]:/, drive => drive.toUpperCase());
    } else {
      const own = home && inside(home);
      text = own ? '~/' + own : path;
    }
  }
  const parts = text.split(/[\\/]/);
  if (root !== undefined) return { parts: [folders[root].name, ...parts], rank: root };
  return { parts, rank: /^<.+>$/.test(parts[0]) ? LAST : LAST - 1 };
}
