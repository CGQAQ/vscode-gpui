// The pages of extensions in a window that the debugger has started. The window
// says line by line what their developer tools say, and reads the answers.
import { Shared } from './channel.mjs';
import { Page } from './page.mjs';

/** What such a line starts with, as in `debugged.rs`. */
const MARK = 'Webview debugger ';

class Webview extends Page {
  /** The address of such a page says nothing to anybody. */
  async rename() {
    await super.rename();
    if (this.isPage) this.name = this.info.title ? `Webview ${this.info.title}` : 'Webview';
  }

  get shared() { return this.lines ?? this.parent.shared; }
}

export class Webviews {
  #debug; #tell; #pages = new Map(); #start = ''; #parts; #middle = false; #over = false;

  /** `write` gives a line to the window. */
  constructor(debug, write) {
    this.#debug = debug;
    this.#tell = message => { if (!this.#over) write(JSON.stringify(message) + '\n'); };
    this.#tell({ pages: true });
  }

  /** Takes our lines out of what the window writes. The answer is the rest. */
  take(text) {
    let rest = '';
    text = this.#start + text;
    this.#start = '';
    while (text) {
      const end = text.indexOf('\n');
      if (this.#parts) {
        this.#parts.push(end < 0 ? text : text.slice(0, end));
        if (end < 0) break;
        const line = this.#parts.join('');
        this.#parts = undefined;
        this.#hear(JSON.parse(line));
        text = text.slice(end + 1);
      } else if (!this.#middle && text.startsWith(MARK)) {
        this.#parts = [];
        text = text.slice(MARK.length);
      } else if (!this.#middle && MARK.startsWith(text)) {
        this.#start = text;
        break;
      } else {
        rest += end < 0 ? text : text.slice(0, end + 1);
        this.#middle = end < 0;
        text = end < 0 ? '' : text.slice(end + 1);
      }
    }
    return rest;
  }

  #hear({ page, open, message }) {
    if (open) void this.#meet(page).catch(error => this.#debug.output({ category: 'stderr', output: `Cannot debug a webview. ${error.message}\n` }));
    else if (message) this.#pages.get(page)?.receive(message);
    else this.#pages.get(page)?.end();
  }

  async #meet(page) {
    const lines = new Shared(text => this.#tell({ page, message: JSON.parse(text) })), { root } = lines;
    this.#pages.set(page, lines);
    root.on('end', () => this.#pages.delete(page));
    root.close = () => {
      if (!root.ended) this.#tell({ page });
      lines.end();
    };
    const { targetInfo } = await root.tell('Target.getTargetInfo') ?? {};
    if (targetInfo) await this.#debug.join(root, { info: targetInfo, name: 'Webview', lines }, Webview);
  }

  /** A page has a frame of another site or a worker. */
  attached({ sessionId, targetInfo }, parent) {
    const channel = parent.shared.thread(sessionId);
    channel.close = () => {
      void parent.channel.tell('Target.detachFromTarget', { sessionId });
      channel.end();
    };
    void this.#debug.join(channel, { info: targetInfo, parent }, Webview);
  }

  detached(sessionId) {
    for (const lines of this.#pages.values()) lines.find(sessionId)?.end();
  }

  /** The window goes on without a debugger. */
  dispose() {
    this.#tell({ pages: false });
    this.#over = true;
    for (const lines of [...this.#pages.values()]) lines.end();
  }
}
