// The programs of the test server are in several folders below this one.
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';

let folder = import.meta.dirname;
while (!existsSync(join(folder, 'rg.js'))) folder = dirname(folder);
export const rgPath = join(folder, 'rg.js');
