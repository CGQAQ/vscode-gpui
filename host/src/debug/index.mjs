import { randomUUID } from 'node:crypto';
import { basename } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { filePath } from '../documents.mjs';
import { launchPicker } from './configuration.mjs';
import { chooseDataPoint, validDataPoint } from './data.mjs';
import { Session } from './session.mjs';

export function createDebug({ ext, init, docs, request, resolveInputs, send, report, workspace, activate, dispatch, runDebugTask }) {
  const api = ext.ExtHostDebugService;
  const providers = new Map();
  const breakpoints = new Map();
  const contributions = init.extensions.allExtensions.flatMap(item => item.contributes?.debuggers || []);
  const pick = launchPicker({ workspace, contributions, request, resolveInputs, activate, api, providers });
  const publish = update => send({ type: 'debug', update });
  let active, pending, disconnected = false, counter = 0;

  // Each DAP request replaces its own set. Data and function breakpoints
  // have no source path, but must never be sent or invalidated together.
  const DATA = Symbol('data');
  const group = bp => bp.type === 'data' ? DATA : bp.path;

  function notifyPoints() {
    const points = [], functions = [], data = [];
    for (const bp of breakpoints.values()) {
      const { id, path, line, functionName, mode, result, enabled, condition, hitCondition, logMessage } = bp;
      const common = { verified: result?.verified, message: result?.message, enabled, condition, hitCondition, logMessage };
      if (bp.type === 'function') functions.push({ id, functionName, mode, ...common });
      else if (bp.type === 'data') {
        const { debugType, label, dataId, accessType, canPersist } = bp;
        data.push({ id, debugType, label, dataId, accessType, canPersist, ...common });
      } else points.push({ path, line: line + 1, ...common });
    }
    publish({ kind: 'points', points, functions, data });
  }

  // A slow response to an earlier edit cannot verify a later one.
  const syncing = new Map();
  async function sync(path) {
    const session = active;
    if (!session?.configured) return;
    const token = {};
    syncing.set(path, token);
    const enabled = [];
    for (const point of breakpoints.values()) {
      if (group(point) !== path || !point.enabled) continue;
      if (path === DATA && point.debugType !== session.dto.type) continue;
      const unsupported = session.unsupported(point);
      if (unsupported) point.result = { verified: false, message: 'Adapter does not support ' + unsupported };
      else enabled.push(point);
    }
    try {
      let result;
      if (typeof path === 'string') {
        result = await session.request('setBreakpoints', {
          source: { name: basename(path), path: URI.file(path) },
          breakpoints: enabled.map(({ line, condition, hitCondition, logMessage }) =>
            ({ line: line + 1, condition, hitCondition, logMessage })),
        });
      } else if (path === DATA ? session.supportsData : session.supportsFunctions) {
        const data = path === DATA;
        try {
          result = await session.request(data ? 'setDataBreakpoints' : 'setFunctionBreakpoints', {
            breakpoints: enabled.map(({ dataId, accessType, functionName: name, condition, hitCondition }) => data
              ? { dataId, accessType, condition, hitCondition } : { name, condition, hitCondition }),
          });
        } catch (error) {
          if (session !== active || session.stopping || syncing.get(path) !== token) return;
          // A rejected breakpoint must not tear down an otherwise valid
          // launch. Some adapters reject the whole list instead of one row.
          for (const point of enabled) point.result = { verified: false, message: error.message };
          publish({ kind: 'output', text: (data ? 'Data' : 'Function') + ' breakpoints rejected: ' + error.message });
          notifyPoints();
          return;
        }
      }
      if (session !== active || session.stopping || syncing.get(path) !== token) return;
      enabled.forEach((point, index) => {
        point.result = result?.breakpoints?.[index] ?? { verified: false, message: 'Adapter returned no breakpoint' };
      });
      notifyPoints();
    } finally {
      if (syncing.get(path) === token) syncing.delete(path);
    }
  }

  function breakpointEvent({ reason, breakpoint }) {
    if (breakpoint?.id == null) return;
    const point = [...breakpoints.values()].find(bp => bp.result?.id === breakpoint.id);
    if (!point) return;
    point.result = reason === 'removed'
      ? { verified: false, message: 'Removed by the debug adapter' }
      : breakpoint;
    notifyPoints();
  }

  async function change(added, removed, changed = []) {
    const paths = new Set();
    for (const id of removed) {
      const point = breakpoints.get(id);
      if (point) paths.add(group(point));
      breakpoints.delete(id);
    }
    for (const dto of [...added, ...changed]) {
      const bp = { ...dto, path: dto.type === 'source' ? filePath(dto.uri) : undefined };
      paths.add(group(bp));
      breakpoints.set(dto.id, bp);
    }
    for (const path of paths) syncing.delete(path);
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
        breakpointEvent,
        configure: () => Promise.all([...new Set([...breakpoints.values()].map(group))].map(sync)),
        ended(launched) {
          active = undefined;
          const expired = [];
          for (const bp of breakpoints.values()) {
            delete bp.result;
            if (bp.type === 'data' && !bp.canPersist) expired.push(bp.id);
          }
          if (expired.length) dispatch(change([], expired));
          else notifyPoints();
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
      case 'sync': {
        // A file move resynchronizes source locations only.
        const removed = [...breakpoints.values()].filter(bp => bp.type === 'source').map(bp => bp.id);
        return change(event.points.map(point), removed);
      }
      case 'restoreFunctions': {
        const added = event.functions.filter(bp => !breakpoints.has(bp.id) && bp.functionName.trim())
          .map(bp => ({ ...bp, type: 'function' }));
        return change(added, []);
      }
      case 'dataInfo': {
        const session = active;
        if (!session?.supportsData) return;
        const bp = await chooseDataPoint(session, event, request, send);
        if (!bp || session !== active || !session.supportsData || event.context !== session.context) return;
        const previous = [...breakpoints.values()].find(item => item.type === 'data' &&
          item.debugType === bp.debugType && item.dataId === bp.dataId && item.accessType === bp.accessType);
        if (previous) {
          if (previous.enabled) return;
          return action({ action: 'data', id: previous.id, field: 'enabled' });
        }
        return change([bp], []);
      }
      case 'restoreData': {
        const added = event.data.filter(bp => bp.canPersist === true && validDataPoint(bp) && !breakpoints.has(bp.id))
          .map(bp => ({ ...bp, type: 'data' }));
        return change(added, []);
      }
      case 'data':
      case 'function': {
        const { id, field } = event;
        const value = typeof event.value === 'string' ? event.value.trim() || undefined : undefined;
        if (!id) return event.action === 'function' && value && field === 'functionName'
          ? change([{ id: randomUUID(), type: 'function', functionName: value, enabled: true }], []) : undefined;
        const existing = breakpoints.get(id);
        if (existing?.type !== event.action) return;
        if (field === 'remove') return change([], [id]);
        if (field === 'functionName' && (!value || event.action === 'data')) return;
        if (!['functionName', 'condition', 'hitCondition', 'enabled'].includes(field)) return;
        const { path, result, ...dto } = existing;
        const next = field === 'enabled' ? !existing.enabled : value;
        return change([], [], [{ ...dto, [field]: next }]);
      }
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
        return change(groups.flatMap(group => {
          if (group.type === 'function') return [group];
          if (group.type !== 'sourceMulti') throw new Error('Unsupported breakpoint type: ' + group.type);
          return group.lines.map(line => ({ ...line, uri: group.uri, type: 'source' }));
        }), []);
      },
      $unregisterBreakpoints: (ids, functions = [], data = []) => change([], [...ids, ...functions, ...data]),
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
