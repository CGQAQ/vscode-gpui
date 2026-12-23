// The next file with a name in a folder or above it, like the package "find-up".
import { stat } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';

export default async function findUp(name, { cwd = process.cwd() } = {}) {
  for (let folder = resolve(cwd); ; folder = dirname(folder)) {
    const file = join(folder, name);
    if (await stat(file).then(found => found.isFile(), () => false)) return file;
    if (dirname(folder) === folder) return;
  }
}
