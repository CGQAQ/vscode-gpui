// The extensions of another computer. What they add to the window, such as
// commands, views and grammars, comes from files. This process copies those,
// and nothing that runs, to a folder of the app.
import { createHash, randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, posix } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { root, version as ours } from '../../code-oss.mjs';
import { hostLanguage } from '../localization.mjs';

const FILE = 5e6, ALL = 5e7, FILES = 2000, AT_ONCE = 8, WEEK = 7 * 24 * 3600e3;
const commit = root.split('-').at(-1);

/** The calls between both sides change with every version. Other builds of the same one add a number to it. */
export const fits = server => !!server.commit?.startsWith(commit) || new RegExp(`^${RegExp.escape(ours)}\\d{0,4}$`).test(server.version);

const hash = value => createHash('sha256').update(value).digest('hex').slice(0, 16);
// Whoever scans extensions adds these to the manifest.
const added = new Set(['identifier', 'extensionLocation', 'isBuiltin', 'isUserBuiltin', 'isUnderDevelopment', 'uuid', 'targetPlatform', 'preRelease']);
// Their themes list hundreds of pictures and fonts.
const left = ['iconThemes', 'productIconThemes'];
// The window has no repositories over there yet, so their commands would do nothing.
const later = new Set(['vscode.git', 'vscode.git-base', 'vscode.github', 'vscode.github-authentication']);
const names = new Set(['path', 'url', 'configuration', 'icon', 'light', 'dark', 'fontPath', 'image', 'markdown', 'svg', 'hc', 'hcLight']);

/** A path inside of the extension, or nothing for whatever else a field can hold. */
function inside(value) {
  if (typeof value !== 'string' || !value || value.length > 512 || /^[$/\\]|:|[\0-\x1f]/.test(value)) return;
  const path = posix.normalize(value.replaceAll('\\', '/'));
  if (path !== '.' && !path.split('/').includes('..')) return path;
}

/** The files that a manifest names. */
export function filesOf({ icon, contributes = {} }) {
  const found = new Set([inside(icon)]);
  const look = value => {
    if (!value || typeof value !== 'object') return;
    for (const [name, child] of Object.entries(value)) if (names.has(name)) found.add(inside(child)), look(child); else look(child);
  };
  look(contributes);
  found.delete(undefined);
  return [...found];
}

export function createThere({ environment, scan, files, authority, log }) {
  const at = (...parts) => URI.joinPath(...parts);
  const text = async uri => Buffer.from(await files.readFile(uri, {})).toString();
  const json = async (...parts) => JSON.parse(await text(at(...parts)));
  let room = ALL;

  async function copy(from, folder, name) {
    const uri = at(from, name), to = join(folder, name);
    if (existsSync(to)) return readFileSync(to);
    const { size } = await files.stat(uri);
    if (size > FILE || (room -= size) < 0) throw new Error('It is too large.');
    const bytes = Buffer.from(await files.readFile(uri, {}));
    mkdirSync(dirname(to), { recursive: true });
    writeFileSync(to, bytes);
    return bytes;
  }

  async function mirror(extension, cache) {
    const location = URI.revive(extension.extensionLocation), id = extension.identifier.value ?? extension.identifier.id;
    if (!/^[\w-]+\.[\w-]+$/.test(id)) throw new Error('It has no valid name.');
    const manifest = Object.fromEntries(Object.entries(extension).filter(([name]) => !added.has(name)));
    if (manifest.contributes) manifest.contributes = Object.fromEntries(Object.entries(manifest.contributes).filter(([name]) => !left.includes(name)));
    const content = JSON.stringify(manifest), name = `${id.toLowerCase()}-${hash(location.toString() + content)}`, root = join(cache, name);
    if (!existsSync(root)) {
      const part = join(cache, 'part-' + randomUUID()), wanted = filesOf(manifest).slice(0, FILES);
      // The page of the extension shows these.
      const names = await files.readdir(location).catch(() => []);
      wanted.push(...names.map(([name]) => name).filter(name => /^(readme|changelog)(\.md|\.txt)?$/i.test(name)));
      mkdirSync(part, { recursive: true });
      try {
        // One theme can start from another.
        const themes = new Set((Array.isArray(manifest.contributes?.themes) ? manifest.contributes.themes : []).map(theme => inside(theme?.path)));
        const work = async () => {
          for (let file; (file = wanted.shift());) {
            const bytes = await copy(location, part, file).catch(error => void log(`${id}: ${file} is missing here. ${error.message}`));
            const base = bytes && themes.has(file) && /"include"\s*:\s*"([^"]+)"/.exec(bytes)?.[1];
            const next = base && inside(posix.join(posix.dirname(file), base));
            if (next && !themes.has(next)) themes.add(next), wanted.push(next);
          }
        };
        await Promise.all(Array.from({ length: AT_ONCE }, work));
        writeFileSync(join(part, 'package.json'), content);
        try { renameSync(part, root); } catch (error) { if (!existsSync(root)) throw error; }
      } finally { rmSync(part, { recursive: true, force: true }); }
    }
    return { root, id, version: manifest.version, location: location.toString(), builtin: !!extension.isBuiltin, uuid: extension.uuid };
  }

  return {
    /** Who the server is and what it can run. `list` is a file with all of it, and `changed` whether it says something new. */
    async there({ cache, language = hostLanguage() }) {
      const [server, product] = await Promise.all(['package.json', 'product.json'].map(name => json(environment.appRoot, name)));
      const { version } = server;
      if (!fits({ version, commit: product.commit })) return { value: { version, fits: false } };
      const folder = join(cache, hash(authority)), list = join(folder, 'list.json');
      mkdirSync(folder, { recursive: true, mode: 0o700 });
      const extensions = [];
      for (const extension of await scan(language)) {
        if (later.has(extension.identifier?.value.toLowerCase())) continue;
        try {
          extensions.push(await mirror(extension, folder));
        } catch (error) {
          log(`An extension of the other computer is left out: ${extension.identifier?.value ?? extension.name}. ${error.message}`);
        }
      }
      const content = JSON.stringify({ version, commit: product.commit, extensions });
      const changed = !existsSync(list) || readFileSync(list, 'utf8') !== content;
      if (changed) {
        const part = list + '.' + randomUUID();
        writeFileSync(part, content, { mode: 0o600 });
        renameSync(part, list);
        clean(folder, new Set(extensions.map(({ root }) => root)));
      }
      return { value: { version, fits: true, list, changed } };
    },
  };
}

/** Another window may still use what was here a moment ago. */
function clean(folder, used) {
  for (const name of readdirSync(folder)) {
    const path = join(folder, name);
    try {
      const info = statSync(path);
      if (info.isDirectory() && !used.has(path) && Date.now() - info.mtimeMs > WEEK) rmSync(path, { recursive: true });
    } catch { /* The next time tries again. */ }
  }
}
