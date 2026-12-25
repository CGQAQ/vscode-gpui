import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';

// The native picker and task reviewer are shared by all debug groups. Only
// serialize the interactive part of a launch. An adapter can wait for another
// launch (including a child requested by an extension) before replying.
export function launchReviews({ pick, saveEditors, runDebugTask, dispatch, report, sessions }) {
  const pending = new Map();
  let tail = Promise.resolve(), closed = false;

  const valid = (parent, token) => !closed && !token.isCancellationRequested &&
    (parent == null || sessions.get(parent)?.stopping === false);

  // The owner can cancel. It is the parent, or a session that restarts.
  function review(parent, run, owner = parent) {
    const source = new CancellationTokenSource();
    pending.set(source, owner);
    const result = tail.then(async () => {
      try {
        if (!valid(parent, source.token)) return;
        return await run(source.token);
      } finally {
        pending.delete(source);
        source.dispose();
      }
    });
    tail = result.catch(() => {});
    return result;
  }

  function cancel(owner) {
    for (const [source, other] of pending) {
      if (owner == null || owner === other) source.cancel();
    }
  }

  /** Run what a program needs first. A watcher that still runs is enough. */
  async function before(group, refs, file, token, parent) {
    for (const { folderUri, ref } of refs) {
      if (ref == null) continue;
      const key = JSON.stringify([folderUri, ref]);
      if (group.watchers.get(key)?.isRunning()) continue;
      const pre = await runDebugTask({ folderUri, file, phase: 'preLaunchTask', ref, token });
      if (pre?.cleanup) {
        group.cleanups.push(pre.cleanup);
        group.watchers.set(key, pre);
      }
      if (!pre || !valid(parent, token)) return false;
    }
    return true;
  }

  /** Clean up after a program. The next one starts even if this fails. */
  async function after(posts, token) {
    for (const { folderUri, file, ref } of posts) {
      if (ref != null) await runDebugTask({ folderUri, file, ref, phase: 'postDebugTask', token }).catch(report);
      if (token.isCancellationRequested) return false;
    }
    return true;
  }

  async function finish(group) {
    // A watcher belongs only to its own launch. Other groups' cleanup
    // tasks can be reviewed while that watcher continues to run.
    await Promise.all(group.cleanups.map(cleanup => cleanup().catch(report)));
    if (closed || !group.posts.length) return;
    dispatch(review(undefined, token => after(group.posts, token)));
  }

  async function start(event, begin) {
    const parent = event.options?.parentSessionID;
    const result = await review(parent, async token => {
      // Providers can ignore cancellation. A stale preflight must never
      // hold the picker queue or acquire a task after its parent is gone.
      if (event.saves ?? parent == null) await raceCancellation(saveEditors(), token);
      if (!valid(parent, token)) return;
      const noDebug = event.options?.noDebug ?? sessions.get(parent)?.dto.configuration.noDebug;
      const plan = await raceCancellation(pick({ ...event, noDebug }, token), token);
      if (!plan || !valid(parent, token)) return;
      const group = {
        members: new Set(), restarting: new Set(), cleanups: [], watchers: new Map(), posts: [], starting: true,
        name: plan.name, stopAll: plan.stopAll, parent, testRun: event.options?.testRun?.runId,
        managed: !!parent && event.options.lifecycleManagedByParent === true,
        mergeConsole: !!parent && event.options.repl === 'mergeWithParent',
        // DebugSessionOptions describe the workbench, not the adapter's
        // configuration. Keep them separate even for a compound launch.
        presentation: {
          compact: !!parent && event.options.compact === true,
          suppressDebugStatusbar: event.options?.suppressDebugStatusbar === true,
          suppressDebugToolbar: event.options?.suppressDebugToolbar === true,
          suppressDebugView: event.options?.suppressDebugView === true,
        },
      };
      let committed = false;
      try {
        const refs = [
          { folderUri: plan.folderUri, ref: plan.preLaunchTask },
          ...plan.launches.map(({ folderUri, config }) => ({ folderUri, ref: config.preLaunchTask })),
        ];
        if (!await before(group, refs, event.file, token, parent)) return;
        // Factories may have been disposed or replaced during preLaunchTask.
        for (const launch of plan.launches) launch.validateAdapter();
        // Install every session before releasing the queue, but await the
        // adapters outside it. Stop All can now find the new sessions.
        const started = begin(group, plan.launches);
        committed = true;
        return { started };
      } finally {
        if (!committed) await finish(group);
      }
    });
    return result ? result.started : false;
  }

  return {
    start, finish, cancel, review, before, after,
    shutdown() { closed = true; cancel(); },
  };
}
