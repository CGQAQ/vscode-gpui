// The process between the app and another computer. It holds one connection,
// and ends together with its window.
import { OperatingSystem } from 'vs/base/common/platform.js';
import { RemoteAuthorityResolverError } from 'vs/platform/remote/common/remoteAuthorityResolver.js';
import { connect, createLog } from './connection.mjs';
import { code, createFiles } from './files.mjs';
import { createInput } from './input.mjs';

const systems = { [OperatingSystem.Windows]: 'Windows', [OperatingSystem.Macintosh]: 'macOS', [OperatingSystem.Linux]: 'Linux' };

/** `input` and `output` are streams of bytes. The result settles when the input ends. */
export async function serve(input, output) {
  function send(message, content) {
    if (content) message.bytes = content.byteLength;
    output.write(JSON.stringify(message) + '\n');
    if (content?.byteLength) output.write(content);
  }
  let last;
  const log = createLog((level, text) => {
    if (level === 'error') last = text.split('\n', 1)[0];
    if (level !== 'info') send({ type: 'log', text });
  });
  const next = createInput(input);
  const first = await next();
  if (first?.type !== 'start') return;
  const { authority } = first;

  // Only the resolver of an extension knows where the server listens. It says
  // so again for every attempt, because the place can change.
  const questions = new Map();
  let attempts = 0;
  function resolve() {
    const attempt = ++attempts;
    const { promise, ...answer } = Promise.withResolvers();
    questions.set(attempt, answer);
    send({ type: 'address', attempt });
    return promise;
  }
  function address({ attempt, error, host, port, token }) {
    const answer = questions.get(attempt);
    questions.delete(attempt);
    if (!error) return answer?.resolve({ host, port, token });
    answer?.reject(new RemoteAuthorityResolverError(error.text, error.code));
  }

  const dead = Promise.withResolvers();
  dead.promise.catch(() => {});
  function fail(error) {
    const text = error?.message || String(error);
    dead.reject(new Error(text));
    send({ type: 'state', state: 'failed', text });
  }
  function changed(state, event) {
    if (state === 'lost') send({ type: 'state', state });
    else if (state === 'wait') send({ type: 'state', state: 'waiting', seconds: event.durationSeconds });
    else if (state === 'running') send({ type: 'state', state: 'connecting' });
    else if (state === 'connected') send({ type: 'state', state });
    else fail(new Error(last ?? 'The connection was lost.'));
  }

  async function start() {
    send({ type: 'state', state: 'connecting' });
    // A resolver that fails would be asked five times otherwise.
    let known = await resolve();
    const ask = async () => { const place = known ?? await resolve(); known = undefined; return place; };
    const connection = await connect(ask, { authority, log, changed });
    send({ type: 'state', state: 'connected', system: systems[connection.environment.os] });
    return connection;
  }
  let open;
  const files = start().then(connection => {
    open = connection;
    return createFiles(connection.files, authority);
  });
  files.catch(fail);

  async function answer({ id, type, ...question }) {
    try {
      const work = files.then(files => {
        if (!Object.hasOwn(files, type)) throw new Error('Unknown question ' + type);
        return files[type](question);
      });
      const { value, content } = await Promise.race([work, dead.promise]);
      send({ type: 'answer', id, value }, content);
    } catch (error) {
      send({ type: 'answer', id, error: { code: code(error), text: error?.message || String(error) } });
    }
  }

  for (let message; (message = await next());) {
    if (message.type === 'address') address(message);
    else answer(message);
  }
  dead.reject(new Error('The window was closed.'));
  // One that is still on its way ends with the process.
  open?.end();
}
