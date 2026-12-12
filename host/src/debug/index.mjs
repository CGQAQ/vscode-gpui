import { randomUUID } from 'node:crypto';
import { basename } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { filePath } from '../documents.mjs';
import { launchPicker } from './configuration.mjs';
import { Session } from './session.mjs';

export function createDebug({ ext, init, docs, request, send, report, workspace, activate, dispatch, runDebugTask }) {
  const api = ext.ExtHostDebugService;
  const providers = new Map();
  const breakpoints = new Map();
  const contributions = init.extensions.allExtensions.flatMap(item => item.contributes?.debuggers || []);
  const pick = launchPicker({ workspace, contributions, request, activate, api, providers });
  const publish = update => send({ type: 'debug', update });
  let active, pending, disconnected = false, counter = 0;

  function notifyPoints() {
    publish({ kind: 'points', points: [...breakpoints.values()].map(({ path, line, result, enabled, condition, hitCondition, logMessage }) => ({
      path, line: line + 1, verified: result?.verified, message: result?.message, enabled, condition, hitCondition, logMessage,
    })) });
  }

  async function sync(path) {
    const session = active;
    if (!session?.configured) return;
    // Never downgrade a logpoint or condition to an unconditional stop.
    const enabled = [];
    for (const point of breakpoints.values()) {
      if (point.path !== path || !point.enabled) continue;
      const unsupported = session.unsupported(point);
      if (unsupported) point.result = { verified: false, message: 'Adapter does not support ' + unsupported };
      else enabled.push(point);
    }
    const result = await session.request('setBreakpoints', {
      source: { name: basename(path), path: URI.file(path) },
      breakpoints: enabled.map(({ line, condition, hitCondition, logMessage }) =>
        ({ line: line + 1, condition, hitCondition, logMessage })),
    });
    if (session !== active || session.stopping) return;
    enabled.forEach((point, index) => { point.result = result?.breakpoints?.[index]; });
    notifyPoints();
  }

  async function change(added, removed, changed = []) {
    const paths = new Set();
    for (const id of removed) {
      const point = breakpoints.get(id);
      if (point) paths.add(point.path);
      breakpoints.delete(id);
    }
    for (const dto of [...added, ...changed]) {
      const path = filePath(dto.uri);
      paths.add(path);
      breakpoints.set(dto.id, { ...dto, path });
    }
    notifyPoints();
    await api.$acceptBreakpointsDelta({ added, removed, changed });
    await Promise.all([...paths].map(sync));
  }

  const point = ({ path, line, enabled = true, condition, hitCondition, logMessage }) => ({
    id: randomUUID(), type: 'source', uri: URI.file(path), line: line - 1, character: 0, enabled,
    condition, hitCondition, logMessage,
  });

  function release(source) {
    if (pending === source) pending = undefined;
    source.dispose();
  }

  function stop(id) {
    if (active) return !id || id === active.id ? active.stop() : undefined;
    if (!id) pending?.cancel();
  }

  async function start(event) {
    if (active || pending || disconnected) return false;
    const source = pending = new CancellationTokenSource();
    const token = source.token;
    try {
      const launch = await pick(event, token);
      if (!launch || token.isCancellationRequested) return false;
      const { preLaunchTask, postDebugTask } = launch.config;
      const context = { folderUri: launch.folderUri, file: event.file };
      const pre = preLaunchTask == null || await runDebugTask({
        ...context, phase: 'preLaunchTask', ref: preLaunchTask, token,
      });
      if (!pre || token.isCancellationRequested || disconnected) {
        await pre?.cleanup?.();
        return false;
      }
      const session = new Session({
        api, handle: ++counter, ...launch, publish,
        configure: () => Promise.all([...new Set([...breakpoints.values()].map(bp => bp.path))].map(sync)),
        ended(launched) {
          active = undefined;
          for (const bp of breakpoints.values()) delete bp.result;
          notifyPoints();
          // A rejected launch never owned a running debuggee. On shutdown
          // there is no workbench left to approve a new task.
          const runPost = launched && !disconnected && postDebugTask != null;
          if (!runPost && !pre.cleanup) return;
          const post = pending = new CancellationTokenSource();
          // Reap any pre-launch watchers before the next review takes
          // ownership of the native Tasks panel, including on failed launch.
          const finish = async () => {
            await pre.cleanup?.();
            if (runPost) await runDebugTask({
              ...context, phase: 'postDebugTask', ref: postDebugTask, token: post.token,
            });
          };
          dispatch(finish().finally(() => release(post)));
        },
      });
      active = session;
      try {
        return await session.start();
      } catch (error) {
        await session.stop(false);
        if (error.message === 'Debug session ended') return false;
        throw error;
      }
    } finally {
      release(source);
    }
  }

  async function action(event) {
    switch (event.action) {
      case 'sync': return change(event.points.map(point), [...breakpoints.keys()]);
      case 'edit':
      case 'toggle': {
        const existing = [...breakpoints.values()].find(bp => bp.path === event.path && bp.line === event.line - 1);
        if (event.action === 'toggle') return existing ? change([], [existing.id]) : change([point(event)], []);
        const { field, value } = event;
        if (!['condition', 'hitCondition', 'logMessage'].includes(field) || typeof value !== 'string') return;
        const text = value.trim() ? value : undefined;
        if (!existing) return text ? change([point({ ...event, [field]: text })], []) : undefined;
        if (existing[field] === text) return;
        // Preserve the extension-side SourceBreakpoint ID and its other fields.
        const { path, result, ...dto } = existing;
        return change([], [], [{ ...dto, [field]: text }]);
      }
      case 'start': return start(event);
      case 'stop': return stop();
      case 'frame': return active?.selectFrame(event.id);
      case 'variables': return active?.variables(event.id);
      case 'watch': return active?.watch(event);
      case 'setValue': return active?.setValue(event);
      case 'evaluate': {
        const session = active;
        if (!session) return;
        const answer = await request({ type: 'pick', title: 'Debug Console', placeholder: 'Evaluate expression in selected frame' });
        if (answer.ok && session === active) await session.evaluate(answer.value);
        return;
      }
      default: return active?.control(event.action);
    }
  }

  return {
    action,
    shutdown() { disconnected = true; return stop(); },
    service: {
      // Descriptor factories and trackers live in the upstream extension host.
      $registerDebugTypes() {}, $sessionCached() {},
      $registerDebugAdapterDescriptorFactory() {}, $unregisterDebugAdapterDescriptorFactory() {},
      $registerDebugConfigurationProvider(type, trigger, provide, resolve, substituted, handle) {
        providers.set(handle, { type, initial: trigger === 1 && provide, resolve, substituted });
      },
      $unregisterDebugConfigurationProvider(handle) { providers.delete(handle); },
      $startDebugging: (folderUri, requested) => start({ folderUri, requested, file: docs.activeFile() }),
      $stopDebugging: stop,
      $setDebugSessionName(id, name) {
        if (active?.id !== id) return;
        active.dto.name = name;
        return api.$acceptDebugSessionNameChanged(id, name);
      },
      $customDebugAdapterRequest(id, command, args) {
        if (id !== active?.id) throw new Error('Debug session ended');
        return active.request(command, args);
      },
      $appendDebugConsole(text) { publish({ kind: 'output', text }); },
      $getDebugProtocolBreakpoint: (id, bp) => active?.id === id ? breakpoints.get(bp)?.result : undefined,
      $registerBreakpoints(groups) {
        if (groups.some(group => group.type !== 'sourceMulti')) throw new Error('Only source breakpoints are supported');
        return change(groups.flatMap(group => group.lines.map(line => ({
          ...line, uri: group.uri, type: 'source',
        }))), []);
      },
      $unregisterBreakpoints: ids => change([], ids),
      $acceptDAMessage(handle, message) {
        const session = active;
        if (handle !== session?.handle) return;
        session.receive(message).catch(error => {
          if (session !== active || error.message === 'Debug session ended') return;
          report(error);
          if (message.event === 'initialized') session.stop().catch(report);
        });
      },
      $acceptDAError(handle, _name, message) {
        if (handle !== active?.handle || active.stopping) return;
        report(new Error('Debug adapter: ' + message));
        active.stop(false).catch(report);
      },
      $acceptDAExit(handle, code) {
        if (handle !== active?.handle || active.stopping) return;
        if (code) publish({ kind: 'output', text: 'Debug adapter exited with code ' + code });
        active.stop(false).catch(report);
      },
    },
  };
}
