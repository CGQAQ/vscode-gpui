// What the window asks about files of a repository. The answers come in the
// order of the questions, and each can be an error with its code.
import * as fs from 'node:fs/promises';
import { basename, dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';

const isWindows = process.platform === 'win32';

/** A path of the window always has slashes, and one before the letter of a drive. */
export const pathHere = path => isWindows ? path.replace(/^\/(?=[a-z]:)/i, '').replace(/^([a-z]:)$/i, '$1/').replaceAll('/', '\\') : path;
export const pathThere = path => isWindows ? '/' + path.replace(/^\\\\\?\\/, '').replaceAll('\\', '/') : path;

const kind = entry => entry.isFile() ? 'file' : entry.isDirectory() ? 'folder' : entry.isSymbolicLink() ? 'link' : 'other';
const facts = info => ({ kind: kind(info), size: info.size, time: info.mtime.getTime(), mode: info.mode, links: info.nlink,
  ino: String(info.ino), dev: String(info.dev) });

/** Reads at most so many bytes, also from files that say nothing about their size. */
async function read(path, most) {
  const file = await fs.open(path, 'r');
  try {
    const parts = [], info = await file.stat();
    let size = 0;
    while (size < most) {
      const part = Buffer.allocUnsafe(Math.min(most - size, Math.max(64 * 1024, info.size - size)));
      const { bytesRead } = await file.read(part, 0, part.length, null);
      if (!bytesRead) break;
      parts.push(part.subarray(0, bytesRead));
      size += bytesRead;
    }
    return { info, data: Buffer.concat(parts) };
  } finally { await file.close(); }
}

const near = path => join(dirname(path), `.${basename(path)}.${randomUUID().slice(0, 8)}`);

/** A new file in the same folder. */
async function beside(path, data, mode) {
  const part = near(path);
  try {
    const file = await fs.open(part, 'wx', mode === undefined ? 0o666 : mode & 0o777);
    try {
      await file.writeFile(data);
      if (mode !== undefined && !isWindows) await file.chmod(mode & 0o7777);
      await file.sync();
    } finally { await file.close(); }
    return part;
  } catch (error) {
    await fs.rm(part, { force: true });
    throw error;
  }
}

/** Nobody ever sees half of the text. */
async function replace(path, data) {
  // A link stays one.
  path = await fs.realpath(path).catch(() => path);
  // Who may use the file stays as it is.
  const mode = await fs.stat(path).then(({ mode }) => mode, () => undefined);
  const part = await beside(path, data, mode);
  try { await fs.rename(part, path); }
  catch (error) {
    await fs.rm(part, { force: true });
    throw error;
  }
}

/** Never takes the place of another file. */
async function renameNew(from, to) {
  // A second name is the only way that fails by itself if there is a file.
  if ((await fs.lstat(from)).isFile()) {
    try {
      await fs.link(from, to);
      return await fs.unlink(from);
    } catch (error) { if (error.code === 'EEXIST') throw error; }
  }
  if (await fs.lstat(to).then(() => true, () => false)) throw Object.assign(new Error('There is a file already.'), { code: 'EEXIST' });
  await fs.rename(from, to);
}

const calls = {
  async lstat({ path }) { return facts(await fs.lstat(path)); },
  async stat({ path }) { return facts(await fs.stat(path)); },
  async real({ path }, { names }) { return pathThere((await names)(await fs.realpath(path))); },
  async list({ path }) { return (await fs.readdir(path, { withFileTypes: true })).map(entry => [entry.name, kind(entry)]); },
  async read({ path, most = Infinity }, { pack }) {
    const { info, data } = await read(path, most);
    return { ...facts(info), data: await pack(data) };
  },
  async write({ path, data, fresh }) {
    const bytes = Buffer.from(data, 'base64');
    if (fresh) await fs.writeFile(path, bytes, { flag: 'wx' });
    else await replace(path, bytes);
  },
  /** For a file that gets its place later. */
  async beside({ path, data, mode }) { return { path: pathThere(await beside(path, Buffer.from(data, 'base64'), mode)) }; },
  async aside({ path }) {
    const to = near(path);
    await fs.rename(path, to);
    return { path: pathThere(to) };
  },
  async chmod({ path, mode }) { await fs.chmod(path, mode); },
  /** Add to the end of a file. */
  async mkdir({ path }) { await fs.mkdir(path, { recursive: true }); },
  async rename({ path, to, over }) { await (over ? fs.rename : renameNew)(path, pathHere(to)); },
  async copy({ path, to }) { await fs.copyFile(path, pathHere(to)); },
  async link({ path, to }) { await fs.symlink(path, pathHere(to), isWindows ? 'junction' : 'dir'); },
  /** Copy files and folders that are not in the other folder yet. The answer is what did not work. */
  async bring({ path: from, to: there, names }) {
    const to = pathHere(there), rest = names.values(), missed = [];
    const work = async () => {
      for (const name of rest) {
        const target = join(to, name);
        try {
          if (await fs.lstat(target).then(() => true, error => { if (error.code !== 'ENOENT') throw error; })) continue;
          await fs.mkdir(dirname(target), { recursive: true });
          await fs.cp(join(from, name), target, { recursive: true, verbatimSymlinks: true });
        } catch (error) { missed.push(`${name}: ${error.message}`); }
      }
    };
    await Promise.all(Array.from({ length: 15 }, work));
    return missed;
  },
  async remove({ path }) { await fs.unlink(path); },
  async rmdir({ path }) { await fs.rmdir(path); },
  async removeAll({ path }) { await fs.rm(path, { recursive: true, maxRetries: 3 }); },
};
// These change nothing, so they need no turn.
const reads = new Set(['lstat', 'stat', 'real', 'list', 'read']);

/** `names` turns a real path into the one that the window knows, once it is there. */
export async function answerFiles(questions, { pack, names }) {
  const ask = async ({ do: what, path, ...more }) => {
    try {
      if (!Object.hasOwn(calls, what)) throw new Error('Unknown question ' + what);
      return { value: await calls[what]({ ...more, path: pathHere(path) }, { pack, names }) ?? null };
    } catch (error) {
      return { error: { code: error.code ?? '', text: error.message } };
    }
  };
  if (questions.every(question => reads.has(question.do))) return Promise.all(questions.map(ask));
  const answers = [];
  for (const question of questions) {
    answers.push(await ask(question));
    // What follows would build on it.
    if (answers.at(-1).error) break;
  }
  return answers;
}
