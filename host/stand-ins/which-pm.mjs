// The package manager that made node_modules, like the package "which-pm".
import { readFile, stat } from 'node:fs/promises';
import { join } from 'node:path';

const exists = path => stat(path).then(() => true, () => false);

export default async function whichPM(folder) {
  const modules = join(folder, 'node_modules');
  if (await exists(join(modules, '.yarn-integrity'))) return { name: 'yarn' };
  const notes = await readFile(join(modules, '.modules.yaml'), 'utf8').catch(() => '');
  // The file is YAML or JSON. One line is enough here.
  const [, name, version] = /^\s*"?packageManager"?:\s*["']?(@?[^@\s"']+)(?:@([^\s"',]+))?/m.exec(notes) ?? [];
  if (name) return { name, version };
  return await exists(modules) ? { name: 'npm' } : null;
}
