// What the Debug Console shows of one session: the output of the program, the
// answers to what the user typed, and the values inside of both.
import { basename, isAbsolute } from 'node:path';
import { sourceInfo, sourcePath } from './source.mjs';
import { describe, resolveLazy, visibleValues } from './values.mjs';

const STREAMS = ['stderr', 'console'];
const GROUPS = ['start', 'startCollapsed', 'end'];

export class ConsoleLines {
  #session;
  #send;
  /** Values take a request. The order of the lines stays that of the events. */
  #order = Promise.resolve();
  /** The texts that only the debugger has, by their address. */
  #sources = new Map();

  constructor(session, send) {
    this.#session = session;
    this.#send = send;
  }

  source(uri) { return this.#sources.get(uri); }

  #publish(line) { this.#session.publish({ kind: 'output', ...line }); }

  #inOrder(work) {
    this.#order = this.#order.then(work).catch(error => {
      if (!this.#session.stopping) this.#publish({ text: error.message });
    });
  }

  /** The line of the program that wrote something. */
  #place({ source, line, column }) {
    if (!source || !line) return;
    const generated = sourceInfo(source, this.#session.id);
    const path = generated ? undefined : sourcePath(source.path);
    const uri = generated?.uri.toString();
    if (uri) this.#sources.set(uri, generated);
    const name = typeof source.name === 'string' && source.name || generated?.title || path && basename(path);
    if (name) return { name, uri, path: path && isAbsolute(path) ? path : undefined, line, column: column || 1 };
  }

  /** The values inside of another one, or why there are none. */
  async #values(reference) {
    const ask = (command, args) => this.#session.request(command, args);
    try {
      const { variables } = await ask('variables', { variablesReference: reference });
      const values = visibleValues(variables).map(value => resolveLazy(ask, value).catch(() => value));
      return (await Promise.all(values)).map(value => ({ name: String(value.name ?? ''), ...describe(value) }));
    } catch (error) {
      return [{ name: '', value: error.message, reference: 0, failed: true }];
    }
  }

  print(body) {
    const { output, category, group, variablesReference } = body;
    const text = typeof output === 'string' ? output : '';
    const line = {
      stream: STREAMS.includes(category) ? category : 'stdout', source: this.#place(body),
      styled: this.#session.isStyled(true) || undefined,
    };
    if (category === 'important' && text) this.#send({ type: 'message', level: 'info', text });
    if (!(variablesReference > 0)) {
      const kind = GROUPS.includes(group) ? group : undefined;
      if (text || kind) this.#inOrder(() => this.#publish({ text, group: kind, ...line }));
      return;
    }
    const inside = this.#values(variablesReference);
    this.#inOrder(async () => {
      const values = await inside;
      // The debugger often has a better text for a single value, with colors.
      if (text && values.length < 2) return this.#publish({ text, reference: values[0]?.reference, ...line });
      line.styled = this.#session.isStyled(false) || undefined;
      for (const { value, type, reference, evaluateName, failed } of values) {
        this.#publish({ ...line, text: value, value: true, type, reference, expression: evaluateName, failed });
      }
    });
  }

  /** What the user typed, and the answer to it. */
  async evaluate(expression, frameId) {
    this.#publish({ text: expression, input: true });
    let line;
    try {
      const reply = await this.#session.request('evaluate', { expression, frameId, context: 'repl' });
      const { value, type, reference } = describe(reply ?? {});
      line = { text: value, type, reference, styled: this.#session.isStyled(false) || undefined };
    } catch (error) {
      line = { text: error.message, failed: true };
    }
    if (!this.#session.stopping) this.#publish({ ...line, value: true, expression });
    return !line.failed;
  }

  /** The user opened a value. `line` and `console` say where it is in the window. */
  async open({ console, line, id }) {
    const items = await this.#values(id);
    this.#session.publish({ kind: 'consoleValues', console, line, parent: id, items });
  }
}
