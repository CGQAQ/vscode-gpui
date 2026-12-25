// The programs that the window has started here. All of them are Git.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { pathHere } from './files.mjs';

const isWindows = process.platform === 'win32';
// Reads run together. More would only wait for each other.
const TOGETHER = 12;
// This much goes on its way before the end.
const PART = 512 * 1024;
// Something that Git has started can keep the pipes, such as a program that watches files.
const REST = 250;
const PATIENCE = 3000;

/** An argument is a text, or a path with what stands before it. */
const plain = arg => typeof arg === 'string' ? arg : (arg.before ?? '') + pathHere(arg.path);

/** Nothing of Git comes from the environment of the server. It could lead to another repository. */
function environment(changes) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^GIT_/i.test(name)));
  for (const [name, value] of Object.entries(changes ?? {})) if (value === null) delete env[name]; else env[name] = plain(value);
  return env;
}


function end(child) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  if (isWindows) {
    const kill = `${process.env.SystemRoot}\\System32\\taskkill.exe`;
    spawn(kill, ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore', windowsHide: true }).on('error', () => child.kill());
    return;
  }
  const signal = name => { try { process.kill(-child.pid, name); } catch { child.kill(name); } };
  // Git removes what it has made.
  signal('SIGTERM');
  setTimeout(() => { if (child.exitCode === null && child.signalCode === null) signal('SIGKILL'); }, PATIENCE).unref();
}

/** `asking` helps those that may ask in the window. */
export function createRuns({ tell, asking, pack }) {
  const all = new Map(), queue = [];
  let git, active = 0;

  /** The parts of an answer leave in their order. */
  function createSpeaker(id) {
    let last = Promise.resolve();
    return (message, bytes = {}) => {
      last = last.then(async () => {
        const packed = await Promise.all(Object.entries(bytes).filter(([, data]) => data.length).map(async ([name, data]) => [name, await pack(data)]));
        tell({ id, ...message, ...Object.fromEntries(packed) });
      });
    };
  }

  function follow(one, child) {
    const { id, most = Infinity, live } = one, say = createSpeaker(id);
    const waiting = { out: [], err: [] }, sizes = { out: 0, err: 0 };
    let total = 0, over = false, status, timer, done = false;
    const take = name => {
      const data = Buffer.concat(waiting[name]);
      waiting[name] = [];
      sizes[name] = 0;
      return data;
    };
    const finish = () => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      const bytes = { out: take('out'), err: take('err') };
      one.settle(over || one.stopped ? undefined : one.hash.digest('hex'));
      say({ end: true, code: status?.code ?? null, signal: status?.signal ?? undefined, over: over || undefined }, bytes);
      one.leave();
    };
    // The pipes can have more to say after the end.
    const soon = () => {
      if (!status || done) return;
      clearTimeout(timer);
      timer = setTimeout(finish, REST);
    };
    const hear = (name, data) => {
      if (done || over) return;
      waiting[name].push(data);
      sizes[name] += data.length;
      if (name === 'out') {
        one.hash.update(data);
        total += data.length;
        if (total > most) {
          over = true;
          end(child);
        }
      }
      if (live && name === 'err' || sizes[name] >= PART) say({}, { [name]: take(name) });
      soon();
    };
    child.stdout.on('data', data => hear('out', data));
    child.stderr.on('data', data => hear('err', data));
    child.on('exit', (code, signal) => {
      status = { code, signal };
      soon();
    });
    child.on('close', finish);
    child.on('error', error => {
      if (done || child.pid !== undefined) return;
      done = true;
      one.settle();
      say({ failed: { code: error.code, text: error.message } });
      one.leave();
    });
  }

  function run(one) {
    const { id, cwd, args, env, input } = one;
    if (!git) {
      one.settle();
      one.leave();
      return tell({ id, failed: { code: 'NOGIT', text: 'Git is not installed.' } });
    }
    one.hash = createHash('sha256');
    const wanted = environment(env);
    if (one.asks = asking.wants(env)) asking.prepare(id, wanted);
    let child;
    try {
      child = spawn(git, args.map(plain), {
        cwd: pathHere(cwd), env: wanted, windowsHide: true, detached: !isWindows, stdio: [input === undefined ? 'ignore' : 'pipe', 'pipe', 'pipe'],
      });
    } catch (error) {
      one.settle();
      one.leave();
      return tell({ id, failed: { code: error.code, text: error.message } });
    }
    one.child = child;
    follow(one, child);
    // Git can end before it has read all.
    child.stdin?.on('error', () => {}).end(Buffer.from(input, 'base64'));
  }

  function next() {
    while (queue.length && active < TOGETHER) {
      const one = queue.shift();
      active++;
      run(one);
    }
  }

  return {
    use(path) { git = path; },
    /** With `after`, it only runs if another one has said what the window expects. */
    async start(message) {
      const { id, after } = message, said = Promise.withResolvers();
      const one = { ...message, said: said.promise, settle: said.resolve, stopped: false };
      one.leave = () => {
        active--;
        asking.forget(id);
        // Others may still want to know what it has said.
        setTimeout(() => all.delete(id), 60000).unref();
        next();
      };
      all.set(id, one);
      if (after && await all.get(after.id)?.said !== after.hash || one.stopped) {
        one.settle();
        all.delete(id);
        return tell({ id, skipped: true });
      }
      // Whoever waits for a password must not hold up the others.
      if (asking.wants(message.env)) active++, run(one);
      else {
        queue.push(one);
        next();
      }
    },
    stop({ id }) {
      const one = all.get(id);
      if (!one || one.stopped) return;
      one.stopped = true;
      const at = queue.indexOf(one);
      if (at >= 0) {
        queue.splice(at, 1);
        one.settle();
        all.delete(id);
        tell({ id, skipped: true });
      } else if (one.child) end(one.child);
    },
    dispose() { for (const { child } of all.values()) if (child) end(child); },
  };
}
