// Writes logs into files at once, like the package "@vscode/spdlog". Its levels
// count from trace to off, and one file keeps everything.
import { appendFileSync, mkdirSync } from 'node:fs';
import { dirname } from 'node:path';

const names = ['trace', 'debug', 'info', 'warning', 'error', 'critical'];

class Logger {
  #file;
  #level = 2;
  #bare = false;
  constructor(file) {
    this.#file = file;
    mkdirSync(dirname(file), { recursive: true });
  }
  #write(level, text) {
    if (level < this.#level) return;
    const time = new Date().toISOString().replace('T', ' ').slice(0, -1);
    try { appendFileSync(this.#file, this.#bare ? text : `${time} [${names[level]}] ${text}\n`); } catch { /* Its folder may be gone. */ }
  }
  trace(text) { this.#write(0, text); }
  debug(text) { this.#write(1, text); }
  info(text) { this.#write(2, text); }
  warn(text) { this.#write(3, text); }
  error(text) { this.#write(4, text); }
  critical(text) { this.#write(5, text); }
  setLevel(level) { this.#level = level; }
  setPattern() {}
  clearFormatters() { this.#bare = true; }
  flush() {}
  drop() {}
}

export function setFlushOn() {}
export async function createAsyncRotatingLogger(name, file) { return new Logger(file); }
