// Runs a program that ends together with whoever started it, however that ends.
import { pathToFileURL } from 'node:url';

process.stdin.on('close', () => process.exit()).resume();
process.argv.splice(1, 1);
await import(pathToFileURL(process.argv[1]));
