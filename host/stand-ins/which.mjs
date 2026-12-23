// The full path of a program, like the package "which".
import { constants } from 'node:fs';
import { access, stat } from 'node:fs/promises';
import { delimiter, join } from 'node:path';

const windows = process.platform === 'win32';

export default async function which(name) {
  const endings = windows && !/\.\w+$/.test(name) ? (process.env.PATHEXT || '.EXE;.CMD;.BAT;.COM').split(';') : [''];
  for (const folder of (process.env.PATH ?? '').split(delimiter)) {
    if (!folder) continue;
    for (const ending of endings) {
      const file = join(folder.replace(/^"(.*)"$/, '$1'), name + ending);
      try {
        await access(file, windows ? constants.F_OK : constants.X_OK);
        if ((await stat(file)).isFile()) return file;
      } catch { /* The next folder may have it. */ }
    }
  }
  throw Object.assign(new Error('not found: ' + name), { code: 'ENOENT' });
}
