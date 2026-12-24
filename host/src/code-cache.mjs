import { flushCompileCache } from 'node:module';

// Node.js looks at this name when it starts. Programs that extensions start
// would keep their own code in the same folder.
const NAME = 'NODE_COMPILE_CACHE', folder = process.env[NAME];
delete process.env[NAME];

// A process that is stopped before it ends by itself keeps nothing.
if (folder) setTimeout(() => flushCompileCache(), 10_000).unref();

/** What another extension host starts with. */
export const hostEnvironment = () => folder ? { ...process.env, [NAME]: folder } : process.env;
