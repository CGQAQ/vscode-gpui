// Bounded reads of declarative assets beneath a canonical extension root.
import { constants } from 'node:fs';
import { lstat, open, realpath } from 'node:fs/promises';
import { join, relative } from 'node:path';

const FILE_LIMIT = 2 * 1024 * 1024;

export async function readContribution(file, budget) {
  // setup() supplies canonical extension roots. Refuse links at every level,
  // and verify the opened handle still denotes the checked regular file.
  let dir = file.root;
  for (const part of file.parts.slice(0, -1)) {
    dir = join(dir, part);
    if (!(await lstat(dir)).isDirectory()) return;
  }
  const meta = await lstat(file.path);
  if (!meta.isFile() || !meta.size || meta.size > FILE_LIMIT || meta.size > budget.input) return;
  const handle = await open(file.path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const { dev, ino, size } = await handle.stat();
    // Windows realpath can return an uppercase drive even for a lowercase URI.fsPath.
    if (meta.dev !== dev || meta.ino !== ino || meta.size !== size || relative(file.path, await realpath(file.path))) return;
    if (size > budget.input) return;
    budget.input -= size;
    const buffer = Buffer.alloc(size);
    let offset = 0;
    while (offset < size) {
      const { bytesRead } = await handle.read(buffer, offset, size - offset, offset);
      if (!bytesRead) return;
      offset += bytesRead;
    }
    if ((await handle.stat()).size !== size) return;
    return new TextDecoder('utf-8', { fatal: true }).decode(buffer);
  } finally {
    await handle.close();
  }
}
