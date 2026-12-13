import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';

// The native picker and task reviewer are shared by all debug groups. Only
// serialize the interactive part of a launch. An adapter can wait for another
// launch (including a child requested by an extension) before replying.
export function launchReviews({ pick, runDebugTask, dispatch, report, sessions }) {
  const pending = new Map();
  let tail = Promise.resolve(), closed = false;

  const valid = (parent, token) => !closed && !token.isCancellationRequested &&
    (parent == null || sessions.get(parent)?.stopping === false);

  function review(parent, run) {
    const source = new CancellationTokenSource();
    pending.set(source, parent);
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

  function cancel(parent) {
    for (const [source, owner] of pending) {
      if (parent == null || owner === parent) source.cancel();
    }
  }

  async function finish(group) {
    // A watcher belongs only to its own launch. Other groups' cleanup
    // tasks can be reviewed while that watcher continues to run.
    await Promise.all(group.cleanups.map(cleanup => cleanup().catch(report)));
    if (closed || !group.posts.length) return;
    dispatch(review(undefined, async token => {
      for (const post of group.posts) {
        if (token.isCancellationRequested) break;
        await runDebugTask({ ...post, phase: 'postDebugTask', token }).catch(report);
      }
    }));
  }

  async function start(event, begin) {
    const parent = event.options?.parentSessionID;
    const result = await review(parent, async token => {
      // Providers can ignore cancellation. A stale preflight must never
      // hold the picker queue or acquire a task after its parent is gone.
      const noDebug = event.options?.noDebug ?? sessions.get(parent)?.dto.configuration.noDebug;
      const plan = await raceCancellation(pick({ ...event, noDebug }, token), token);
      if (!plan || !valid(parent, token)) return;
      const group = {
        members: new Set(), cleanups: [], posts: [], starting: true,
        name: plan.name, stopAll: plan.stopAll, parent,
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
        for (const { folderUri, ref } of [
          { folderUri: plan.folderUri, ref: plan.preLaunchTask },
          ...plan.launches.map(({ folderUri, config }) => ({ folderUri, ref: config.preLaunchTask })),
        ]) {
          if (ref == null) continue;
          const pre = await runDebugTask({ folderUri, file: event.file, phase: 'preLaunchTask', ref, token });
          if (pre?.cleanup) group.cleanups.push(pre.cleanup);
          if (!pre || !valid(parent, token)) return;
        }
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
    start, finish, cancel, review,
    shutdown() { closed = true; cancel(); },
  };
}
