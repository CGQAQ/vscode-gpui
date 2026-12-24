// The part of "byline" that the Git extension uses: lines out of pieces of text.
import { EventEmitter } from 'node:events';

export class LineStream extends EventEmitter {
  #rest = '';

  write(text) {
    const lines = (this.#rest + text).split(/\r\n|[\n\r]/);
    this.#rest = lines.pop();
    for (const line of lines) if (line) this.emit('data', line);
    return true;
  }
}
// Only code that is not used here asks for more.
export default undefined;
