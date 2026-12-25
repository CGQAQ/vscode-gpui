import { serve } from './link.mjs';

// The app is gone when nobody reads any more.
process.stdout.on('error', () => process.exit());
await serve(process.stdin, process.stdout);
// The last words to the server need a moment.
setTimeout(() => process.exit(), 200);
