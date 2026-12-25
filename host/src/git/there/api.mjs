// The API of VS Code's Git extension, for the extensions over there. It reads
// with the Git beside it. What can ask for something, or belongs to the
// window, goes to the window.
import { answer, createOffers, tell as tellModel } from '../asked.mjs';
import bridge from '../bridge.cjs';
import { pathHere, pathThere } from './files.mjs';
import { createRuns } from './runs.mjs';

// These have nothing to ask. A whole file doesn't have to go to the window and back.
const reads = new Set(['blame', 'cat-file', 'check-ignore', 'config', 'diff', 'diff-files', 'diff-index', 'diff-tree', 'for-each-ref', 'log',
  'ls-files', 'ls-tree', 'merge-base', 'rev-list', 'rev-parse', 'shortlog', 'show', 'show-ref', 'status']);
// As the window does it.
const usual = { LANGUAGE: 'en', LC_ALL: 'en_US.UTF-8', LANG: 'en_US.UTF-8', GIT_PAGER: 'cat', GIT_TERMINAL_PROMPT: '0' };
const nobody = { wants: () => false, prepare() {}, forget() {} };

/** `program` tells which Git there is. */
export function createApi({ tell, program, log }) {
  const replies = new Map(), outputs = new Map(), reading = new Map();
  let count = 0, awake = false, pending, again = false;

  const say = call => tell({ api: call });
  const ask = call => new Promise(resolve => {
    replies.set(++count, resolve);
    say({ ...call, request: count });
  });

  const runs = createRuns({
    asking: nobody, pack: bytes => bytes,
    tell({ id, out, err, end, code, failed, skipped }) {
      const one = reading.get(id);
      if (out) one.out.push(out);
      if (err) one.err.push(err);
      if (!end && !failed && !skipped) return;
      reading.delete(id);
      const text = parts => Buffer.concat(parts).toString('base64');
      one.resolve(end && code !== null ? { code, stdout: text(one.out), stderr: text(one.err) } : undefined);
    },
  });

  async function look() {
    const { ok, value } = await ask({ op: 'repositories' });
    const rows = ok && Array.isArray(value) ? value : [];
    await bridge.extension?.publish(rows.map(row => ({ ...row, root: pathHere(row.root) })));
  }

  /** The window follows what happens to the files, and tells it. Nothing looks again and again. */
  function refresh() {
    if (!awake) return;
    if (pending) {
      again = true;
      return pending;
    }
    pending = (async () => {
      do {
        again = false;
        await look();
      } while (again);
    })().catch(error => log(`Unable to refresh Git extension state. ${error?.message ?? ''}`)).finally(() => { pending = undefined; });
    return pending;
  }

  function wake() {
    if (awake) return;
    awake = true;
    say({ op: 'wake' });
    queueMicrotask(refresh);
  }

  bridge.host = {
    wake, log, program,
    refresh() { wake(); return refresh(); },
    run({ cwd, args, env, input }, output) {
      const id = ++count;
      if (reads.has(args[0])) {
        const { promise: done, resolve } = Promise.withResolvers();
        reading.set(id, { out: [], err: [], resolve });
        runs.start({ id, cwd, args, env: { ...usual, ...env }, input });
        return { done, stop() { runs.stop({ id }); } };
      }
      outputs.set(id, output);
      const done = ask({ op: 'run', id, cwd: pathThere(cwd), args, env, input, progress: args[0] === 'clone' })
        .then(({ ok, value }) => ok ? value : undefined).finally(() => outputs.delete(id));
      return { done, stop() { say({ op: 'stop', id }); } };
    },
    async branchName(root) { return (await ask({ op: 'branchName', root: pathThere(root) })).value ?? undefined; },
    // There is none over there.
    async trash() { return false; },
    worktreeCreated(root, path) { say({ op: 'worktreeCreated', root: pathThere(root), path: pathThere(path) }); },
    setMessage(root, text) { say({ op: 'message', root: pathThere(root), text }); },
    offer: createOffers(offer => say({ op: 'offer', ...offer, repositories: offer.repositories.map(one => ({ ...one, root: pathThere(one.root) })) })),
  };

  const root = path => path === undefined ? undefined : pathHere(path);
  const kinds = {
    reply({ request, ok, value }) {
      replies.get(request)?.({ ok, value });
      replies.delete(request);
    },
    output({ id, text }) { outputs.get(id)?.(text); },
    message(event) { bridge.extension?.message(root(event.root), event.text); },
    async updated(event) {
      await refresh();
      tellModel(bridge.extension, { ...event, root: root(event.root) });
    },
    async ask({ id, ...question }) {
      const value = await answer(bridge.extension, { ...question, root: root(question.root) }, log);
      say({ op: 'answer', id, value: value ?? null });
    },
  };

  return {
    /** The program has another place now. */
    use: runs.use,
    /** What the window has to say about it. */
    hear: ({ kind, ...event }) => kinds[kind]?.(event),
    dispose() { runs.dispose(); },
  };
}
