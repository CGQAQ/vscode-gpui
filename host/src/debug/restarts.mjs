// Restart. Some debuggers start their program again by themselves. For the
// others the program ends, and the same configuration starts once more. A
// debugger can also ask for that, for example when its program is gone for a
// moment. Then its `data` goes to the next session, and no task runs.
import { raceCancellation, timeout } from 'vs/base/common/async.js';

// VS Code gives a debugger this long to clean up before it starts again.
const PAUSE = 300;

/** The configuration as the file has it now, if it is another one than before. */
async function current({ launch, event: { file } }, { pick, noDebug }, token) {
  if (!await raceCancellation(launch.isChanged(), token)) return launch;
  const plan = await raceCancellation(pick({ ...launch.source, file, noDebug }, token), token);
  return plan?.launches[0];
}

export function restarts({ sessions, groups, reviews, pick, saveEditors, begin, endSessions, isActive, rearm, publish, changed }) {
  // Sessions between their two programs. The window goes on showing them.
  const waiting = new Map();
  const origins = new WeakMap();

  async function run(session, group, token, data) {
    const origin = origins.get(session);
    const { configuration, parent } = session.dto;
    const { file, saves } = origin.event;
    if (saves ?? parent == null) await raceCancellation(saveEditors(), token);
    if (session.stopping || token.isCancellationRequested) return;
    let launch = await current(origin, { pick, noDebug: configuration.noDebug }, token);
    if (!launch || session.stopping || token.isCancellationRequested) return;
    const isAsked = data !== undefined, { folderUri } = launch;
    launch = { ...launch, config: { ...launch.config, __restart: data } };
    const first = { folderUri, file, ref: launch.config.preRestartTask, phase: 'preRestartTask' };
    const refs = [{ folderUri, ref: launch.config.preLaunchTask }, { folderUri, ref: launch.config.postRestartTask, phase: 'postRestartTask' }];
    const runTasks = async posts => isAsked || await reviews.after([first, ...posts], token) && await reviews.before(group, refs, file, token, parent);
    if (session.supportsRestart) {
      if (!await runTasks([{ folderUri: session.dto.folderUri, file, ref: configuration.postDebugTask }])) return;
      if (session.stopping) return;
      origins.set(session, { ...origin, launch });
      publish({ kind: 'restarted', from: session.id, to: session.id });
      await rearm(session);
      await session.restart(launch.config);
      return true;
    }
    waiting.set(session, { isActive: isActive(session) });
    await endSessions(session, { restart: true, leave: isAsked });
    await raceCancellation(timeout(PAUSE), token);
    const posts = group.posts.filter(post => post.session === session);
    group.posts = group.posts.filter(post => post.session !== session);
    if (token.isCancellationRequested) {
      group.posts.push(...posts);
      return;
    }
    if (!await runTasks(posts)) return;
    launch.validateAdapter();
    // The new program answers outside of the queue, like at every start.
    return { started: begin(origin.event, group, [launch], { replaces: session }) };
  }

  return {
    has: session => waiting.has(session),
    /** The sessions to show in addition to the running ones. */
    rows: () => [...waiting.keys()].filter(session => !sessions.has(session.id)),
    active: () => [...waiting].find(([, { isActive }]) => isActive)?.[0],
    wasActive: session => waiting.get(session)?.isActive,
    find: id => [...waiting.keys()].find(session => session.id === id),
    remember: (session, launch, event) => origins.set(session, { launch, event }),
    /** The new program is there. */
    replaced: session => waiting.delete(session),
    async restart(session, data) {
      const group = groups.get(session);
      if (session.stopping || group.restarting.has(session)) return false;
      group.restarting.add(session);
      try {
        const result = await reviews.review(session.dto.parent, token => run(session, group, token, data), session);
        return result?.started ? await result.started : result === true;
      } finally {
        group.restarting.delete(session);
        changed(session, group, waiting.delete(session));
      }
    },
  };
}
