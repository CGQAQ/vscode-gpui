// What a program writes with `console`, and the exceptions that nobody caught.
import { OWN } from './breakpoints.mjs';
import { slashes } from './glob.mjs';
import { describe, format } from './values.mjs';

const ERRORS = ['error', 'warning', 'assert', 'trace'];

export class Console {
  constructor(debug) { this.debug = debug; }

  /** The first place of a stack that is code of the user. */
  async place(target, stack) {
    for (const frame of stack?.callFrames ?? []) {
      if (frame.url.startsWith(OWN) || frame.url.startsWith('node:')) continue;
      const at = await target.locate(frame);
      if (!at || this.debug.sources.isSkipped(at.source)) continue;
      return { source: this.debug.sources.describe(at.source), line: at.line + 1, column: at.column + 1 };
    }
  }

  async write(target, { type, args, stackTrace }) {
    const { debug } = this;
    if (debug.config.outputCapture === 'std') return;
    const again = stackTrace?.callFrames[0]?.url.startsWith('node:internal/console/');
    if (type === 'table') return void (this.table = true);
    if (again && !this.table) return;
    this.table = false;
    const place = await this.place(target, stackTrace);
    const say = body => debug.output({ ...place, ...body });
    switch (type) {
      case 'clear': return say({ category: 'console', output: '\x1b[2J' });
      case 'endGroup': return say({ category: 'stdout', output: '', group: 'end' });
      case 'dir': case 'dirxml': args = args.slice(0, 1);
    }
    const group = type === 'startGroup' ? 'start' : type === 'startGroupCollapsed' ? 'startCollapsed' : undefined;
    let text = format(args);
    if (type === 'assert') text = 'Assertion failed' + (text && text !== 'console.assert' ? ': ' + text : '');
    if (type === 'trace') text = (text && text !== 'console.trace' ? 'Trace: ' + text : 'Trace') + await this.#lines(target, stackTrace);
    if (args.some(arg => arg.subtype === 'error')) text = await this.mapped(target, text);
    // Values with parts can be opened. A single error is its text.
    const open = args.filter(arg => arg.objectId && arg.type !== 'function' && arg.type !== 'symbol');
    const closed = !open.length || group || (args.length === 1 && args[0].subtype === 'error');
    say({ category: ERRORS.includes(type) ? 'stderr' : 'stdout', output: text + '\n', group,
      variablesReference: closed ? undefined : debug.logged(target, open) });
  }

  async #lines(target, stack) {
    const rows = await Promise.all((stack?.callFrames ?? []).filter(({ url }) => !url.startsWith(OWN)).map(async frame => {
      const at = await target.locate(frame);
      const name = at?.source.path ?? frame.url;
      return `\n    at ${frame.functionName || '<anonymous>'} (${name}:${(at?.line ?? frame.lineNumber) + 1}:${(at?.column ?? frame.columnNumber) + 1})`;
    }));
    return rows.join('');
  }

  async thrown(target, { text, exception, stackTrace, url, lineNumber, columnNumber }) {
    this.failed = true;
    const said = exception ? describe(exception, { raw: true }) : '';
    let output = `${text}${said ? ' ' + said : ''}`;
    if (exception?.subtype !== 'error') output += await this.#lines(target, stackTrace);
    output = await this.mapped(target, output);
    let place = await this.place(target, stackTrace);
    if (!place && url) {
      const path = this.debug.sources.pathOf(url);
      if (path) place = { source: { path, name: path.split(/[\\/]/).pop() }, line: lineNumber + 1, column: columnNumber + 1 };
    }
    this.debug.output({ category: 'stderr', output: output + '\n', ...place });
  }

  /** The text of an error with the places of the files that somebody wrote. */
  async mapped(target, text) {
    const scripts = new Map();
    for (const script of target.scripts.values()) {
      // A page only knows addresses. Those of files say where they are.
      if (!script.path || !(script.mapUrl || (target.page && script.url !== script.path))) continue;
      scripts.set(script.url, script);
      scripts.set(slashes(script.path).toLowerCase(), script);
    }
    if (!scripts.size) return text;
    const parts = await Promise.all(text.split(/((?:https?:\/\/[^\s()/]+|(?:file:\/\/)?(?:[a-z]:)?)[\\/][^\n()]*?:\d+:\d+)/i).map(async (part, i) => {
      if (!(i % 2)) return part;
      const [, url, line, column] = /^(.*):(\d+):(\d+)$/.exec(part);
      const script = scripts.get(url) ?? scripts.get(slashes(url).toLowerCase());
      if (!script) return part;
      const at = await target.locate({ scriptId: script.id, lineNumber: line - 1, columnNumber: column - 1 });
      return at.source.path && !at.made ? `${at.source.path}:${at.line + 1}:${at.column + 1}` : part;
    }));
    return parts.join('');
  }
}
