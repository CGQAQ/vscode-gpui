// The process between the app and another computer. It holds one connection,
// and ends together with its window.
import { OperatingSystem } from 'vs/base/common/platform.js';
import { RemoteAuthorityResolverError } from 'vs/platform/remote/common/remoteAuthorityResolver.js';
import { connect, createLog } from './connection.mjs';
import { code, createFiles } from './files.mjs';
import { createInput } from './input.mjs';
import { createInstalls } from './installs.mjs';
import { createTerminals } from './terminals.mjs';
import { createThere } from './there.mjs';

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
  // Nobody waits for the answer when something is watched.
  process.on('unhandledRejection', error => log.error(error));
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
  function address({ attempt, error, host, port, pipe, token }) {
    const answer = questions.get(attempt);
    questions.delete(attempt);
    if (!error) return answer?.resolve({ host, port, pipe, token });
    answer?.reject(new RemoteAuthorityResolverError(error.text, error.code, error.handled));
  }
  // As often as VS Code asks for a new window.
  async function begin() {
    for (let left = 4; ; left--) {
      try {
        return await resolve();
      } catch (error) {
        if (!left || RemoteAuthorityResolverError.isNoResolverFound(error) || RemoteAuthorityResolverError.isNotAvailable(error)) throw error;
      }
    }
  }

  const dead = Promise.withResolvers();
  dead.promise.catch(() => {});
  function fail(error, handled = RemoteAuthorityResolverError.isHandled(error)) {
    const text = error?.message || String(error);
    dead.reject(new Error(text));
    send({ type: 'state', state: 'failed', text, handled });
  }
  let wait, facts;
  function changed(state, event) {
    wait = state === 'wait' ? event : undefined;
    // How long nobody has heard from the other computer.
    const quiet = Math.round(event.millisSinceLastIncomingData);
    if (state === 'lost') send({ type: 'state', state, quiet });
    else if (state === 'wait') send({ type: 'state', state: 'waiting', seconds: event.durationSeconds });
    else if (state === 'running') send({ type: 'state', state: 'connecting', quiet });
    else if (state === 'connected') send({ type: 'state', state, ...facts });
    else fail(new Error(last ?? 'The connection was lost.'), event.handled);
  }

  async function start() {
    send({ type: 'state', state: 'connecting' });
    let known = await begin();
    const ask = async () => { const place = known ?? await resolve(); known = undefined; return place; };
    const connection = await connect(ask, { authority, log, changed });
    const { userHome, settingsPath, os } = connection.environment;
    facts = { system: systems[os], home: userHome.path, settings: settingsPath.path };
    send({ type: 'state', state: 'connected', ...facts });
    return connection;
  }
  let open, leave;
  const files = start().then(connection => {
    open = connection;
    const parts = { ...connection, authority, send, log: text => send({ type: 'log', text }) };
    const { leave: end, ...terminals } = createTerminals(parts);
    leave = end;
    return { ...createFiles(connection.files, authority, send), ...createThere(parts), ...createInstalls(parts), ...terminals };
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
    // The user doesn't want to wait for the next try.
    else if (message.type === 'now') wait?.skipWait();
    else answer(message);
  }
  dead.reject(new Error('The window was closed.'));
  await leave?.();
  // One that is still on its way ends with the process.
  open?.end();
}
