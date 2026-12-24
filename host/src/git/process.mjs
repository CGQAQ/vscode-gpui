// VS Code's library starts Git with this instead of child_process. The window
// does it, with the Git of its settings, and asks for passwords if it has to.
import { EventEmitter } from 'node:events';
import { PassThrough, Writable } from 'node:stream';
import bridge from './bridge.cjs';

// The window takes no other variables from here.
const names = ['GIT_EDITOR', 'GIT_HTTP_USER_AGENT', 'GIT_OPTIONAL_LOCKS', 'VSCODE_GIT_FETCH_SILENT'];

const closed = stream => new Promise(resolve => {
  if (stream.closed) return resolve();
  stream.once('close', resolve);
  // Without a reader it would never end.
  setImmediate(() => { if (stream.readableFlowing === null) stream.resume(); });
});

export function spawn(_program, args, { cwd, env = {}, stdio } = {}) {
  const child = new EventEmitter();
  const [stdout, stderr] = child.stdio = [new PassThrough(), new PassThrough()];
  let running;
  Object.assign(child, { stdout, stderr, stdin: null, killed: false, exitCode: null });

  async function end(code) {
    await Promise.all([closed(stdout), closed(stderr)]);
    child.exitCode = code;
    child.emit('exit', code);
    child.emit('close', code);
  }
  child.kill = () => {
    if (child.killed || child.exitCode !== null) return false;
    child.killed = true;
    running?.stop();
    stdout.destroy();
    stderr.destroy();
    end(null);
    return true;
  };

  async function start(input) {
    if (child.killed) return;
    const extra = Object.fromEntries(names.filter(name => env[name] !== undefined).map(name => [name, env[name]]));
    running = bridge.host.run({ cwd, args, env: extra, input: input?.toString('base64') }, text => {
      if (!child.killed) stderr.write(text);
    });
    const reply = await running.done;
    if (child.killed) return;
    if (!reply) {
      const error = new Error('Git could not start.');
      stdout.destroy();
      stderr.destroy();
      return child.emit('error', error);
    }
    stdout.end(Buffer.from(reply.stdout, 'base64'));
    stderr.end(Buffer.from(reply.stderr, 'base64'));
    await end(reply.code);
  }

  if (stdio?.[0] === 'ignore') {
    // The caller first adds its listeners.
    queueMicrotask(() => start());
  } else {
    const chunks = [];
    child.stdin = new Writable({
      write(chunk, _encoding, done) { chunks.push(chunk); done(); },
      final(done) { start(Buffer.concat(chunks)); done(); },
    });
  }
  return child;
}

export function exec() { throw new Error('Not available'); }
