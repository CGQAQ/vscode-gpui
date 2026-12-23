// The part of parse5's SAX parser that finds the tags of a readme: names,
// attributes and offsets. Comments and the text of scripts are not tags.
import { EventEmitter } from 'node:events';

const skipped = /<!--[\s\S]*?(?:-->|$)|<(script|style|textarea|title)\b[^>]*>[\s\S]*?(?=<\/\1|$)|<(\/?)([a-z][^\s/>]*)((?:"[^"]*"|'[^']*'|[^'">])*)>/gi;
const attribute = /([^\s=/]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s]+)))?/g;

export class SAXParser extends EventEmitter {
  #text = '';
  write(text) { this.#text += text; }
  end() {
    for (const { 0: tag, index, 2: closes, 3: name, 4: rest } of this.#text.matchAll(skipped)) {
      if (!name) continue;
      const location = { startOffset: index, endOffset: index + tag.length };
      if (closes) {
        this.emit('endTag', name.toLowerCase(), location);
        continue;
      }
      const attrs = Array.from(rest.matchAll(attribute), ([, key, ...values]) =>
        ({ name: key.toLowerCase(), value: values.find(value => value !== undefined) ?? '' }));
      this.emit('startTag', name.toLowerCase(), attrs, /\/\s*$/.test(rest), location);
    }
  }
}
