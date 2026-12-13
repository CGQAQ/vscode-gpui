import { randomUUID } from 'node:crypto';
import { basename } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { filePath } from '../documents.mjs';
import { launchPicker } from './configuration.mjs';
import { chooseDataPoint, validDataPoint } from './data.mjs';
import { exceptionFilters } from './exceptions.mjs';
import { cursorLocation } from './cursor.mjs';
import { Session } from './session.mjs';
import { debugSources } from './source.mjs';

export function createDebug({ ext, init, docs, request, resolveInputs, send, report, workspace, activate, dispatch, runDebugTask, menus }) {
  const api = ext.ExtHostDebugService;
  const providers = new Map();
  const breakpoints = new Map();
  const sessions = new Map();
  const exceptions = exceptionFilters(sessions);
  const sources = debugSources({ docs, send, request, init, sessions });
  const adapters = new Map();
  const contributions = init.extensions.allExtensions.flatMap(item => item.contributes?.debuggers || []);
  const pick = launchPicker({ workspace, contributions, request, resolveInputs, activate, api, providers });
  const publish = update => send({ type: 'debug', update });
  let active, pending, disconnected = false, counter = 0;

  // Each DAP request replaces its own set. Data and function breakpoints
  // have no source path, but must never be sent or invalidated together.
  const DATA = Symbol('data');
  const pointGroup = bp => bp.type === 'data' ? DATA : bp.path;

  function notifyPoints() {
    const points = [], functions = [], data = [];
    for (const bp of breakpoints.values()) {
      const { id, path, line, functionName, mode, enabled, condition, hitCondition, logMessage } = bp;
      if (bp.owner && bp.owner !== active?.id) continue;
      const result = active?.results.get(id);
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
  async function sync(session, path) {
    const { syncing, results } = session;
    if (!session.configured) return;
    const token = {};
    syncing.set(path, token);
    const enabled = [];
    for (const point of breakpoints.values()) {
      if (pointGroup(point) !== path || !point.enabled) continue;
      if (path === DATA && (point.debugType !== session.dto.type || (point.owner && point.owner !== session.id))) continue;
      const unsupported = session.unsupported(point);
      if (unsupported) results.set(point.id, { verified: false, message: 'Adapter does not support ' + unsupported });
      else enabled.push(point);
    }
    try {
      let result, cursorIndex;
      if (typeof path === 'string' || (path && typeof path === 'object')) {
        // An adapter-owned source uses its original DAP Source as the key.
        // It cannot collide with a local path, even when labels match.
        const source = typeof path === 'string' ? { name: basename(path), path: URI.file(path) } : path;
        const rows = enabled.map(({ line, condition, hitCondition, logMessage }) =>
          ({ line: line + 1, condition, hitCondition, logMessage }));
        cursorIndex = session.cursor.merge(path, rows);
        result = await session.request('setBreakpoints', { source, breakpoints: rows });
      } else if (path === DATA ? session.supportsData : session.supportsFunctions) {
        const data = path === DATA;
        try {
          result = await session.request(data ? 'setDataBreakpoints' : 'setFunctionBreakpoints', {
            breakpoints: enabled.map(({ dataId, accessType, functionName: name, condition, hitCondition }) => data
              ? { dataId, accessType, condition, hitCondition } : { name, condition, hitCondition }),
          });
        } catch (error) {
          if (session.stopping || syncing.get(path) !== token) return;
          // A rejected breakpoint must not tear down an otherwise valid
          // launch. Some adapters reject the whole list instead of one row.
          for (const point of enabled) results.set(point.id, { verified: false, message: error.message });
          publish({ kind: 'output', text: (data ? 'Data' : 'Function') + ' breakpoints rejected: ' + error.message });
          notifyPoints();
          return;
        }
      }
      if (session.stopping || syncing.get(path) !== token) return;
      enabled.forEach((point, index) => {
        results.set(point.id, result?.breakpoints?.[index] ?? { verified: false, message: 'Adapter returned no breakpoint' });
      });
      notifyPoints();
      if (cursorIndex != null) {
        const binding = result?.breakpoints?.[cursorIndex];
        // During launch an adapter may resolve pending breakpoints only
        // after configurationDone. A paused run requires verification.
        if (!session.cursor.installing && !binding?.verified) publish({ kind: 'output',
          text: 'Run to Cursor: ' + (binding?.message || 'The cursor breakpoint has not been verified.') });
        return binding;
      }
    } finally {
      if (syncing.get(path) === token) syncing.delete(path);
    }
  }

  function breakpointEvent(session, { reason, breakpoint }) {
    if (breakpoint?.id == null) return;
    const point = [...breakpoints.values()].find(bp => session.results.get(bp.id)?.id === breakpoint.id);
    if (!point) return;
    session.results.set(point.id, reason === 'removed'
      ? { verified: false, message: 'Removed by the debug adapter' }
      : breakpoint);
    notifyPoints();
  }

  async function change(added, removed, changed = []) {
    const paths = new Set(), data = [];
    const changedGroup = bp => {
      if (bp.type === 'data') data.push(bp);
      else paths.add(pointGroup(bp));
    };
    const affected = session => {
      const bind = data.some(bp => bp.owner ? bp.owner === session.id : bp.debugType === session.dto.type);
      return bind ? [...paths, DATA] : [...paths];
    };
    for (const id of removed) {
      const point = breakpoints.get(id);
      if (point) changedGroup(point);
      breakpoints.delete(id);
    }
    for (const dto of [...added, ...changed]) {
      const bp = { ...dto, path: dto.type === 'source' ? filePath(dto.uri) : undefined };
      changedGroup(bp);
      breakpoints.set(dto.id, bp);
    }
    for (const session of sessions.values()) {
      for (const path of affected(session)) session.syncing.delete(path);
      for (const id of removed) session.results.delete(id);
      for (const bp of changed) session.results.delete(bp.id);
    }
    notifyPoints();
    await api.$acceptBreakpointsDelta({ added, removed, changed });
    await Promise.all([...sessions.values()].flatMap(session => affected(session).map(path => sync(session, path))));
  }

  const point = ({ path, line, enabled = true, condition, hitCondition, logMessage }) => ({
    id: randomUUID(), type: 'source', uri: URI.file(path), line: line - 1, character: 0, enabled,
    condition, hitCondition, logMessage,
  });

  function release(source) {
    if (pending === source) pending = undefined;
    source.dispose();
  }

  function updateContext() {
    const status = active?.status;
    const state = status === 'paused' ? 'stopped' : status === 'starting' ? 'initializing' : status ?? 'inactive';
    menus.setDebugContext(state, active?.supportsStepBack ?? false);
  }

  function notifySessions() {
    updateContext();
    publish({
      kind: 'sessions', selected: active?.id,
      sessions: [...sessions.values()].map(({ id, label, status, reason, loaded }) =>
        ({ id, name: label, status, reason, loadedSources: loaded.available() })),
    });
  }

  function updateSession(session, update) {
    if (update.kind === 'sourceSupport') return notifySessions();
    if (update.kind === 'sourceRemoved') return publish(update);
    if (update.kind === 'state') notifySessions();
    if (update.kind === 'threads' && session === active) updateContext();
    if (update.kind === 'output' && sessions.size > 1) {
      publish({ ...update, text: '[' + session.label + '] ' + update.text });
    } else if (session === active || update.kind === 'output') {
      publish(update);
    }
  }

  function focus(session) {
    if (!session || session === active || session.stopping) return;
    active?.blur();
    active = session;
    notifyPoints();
    return session.focus();
  }

  function stop(id) {
    if (id) return sessions.get(id)?.stop();
    pending?.cancel();
    return Promise.all([...sessions.values()].map(session => session.stop()));
  }

  // A transport failure arrives independently of the initialize/launch
  // response. Tear down the group before reporting it, including a late
  // initialized event whose configuration failed after launch returned.
  async function adapterFailed(session, error, configuring = false) {
    const targets = configuring || pending ? [...sessions.values()] : [session];
    // Only the failed transport is already disconnected.
    await Promise.all(targets.map(target => target.stop(configuring || target !== session)));
    throw error;
  }

  // The Tasks panel owns one review at a time. A compound owns its pre-launch
  // watchers until the final member exits. Reap them before reviewing post
  // tasks in order, even on cancellation or partial startup failure.
  async function finishGroup(cleanups, posts) {
    const source = pending = new CancellationTokenSource();
    const token = source.token;
    try {
      for (const cleanup of cleanups) await cleanup();
      for (const task of posts) {
        if (disconnected || token.isCancellationRequested) break;
        await runDebugTask({ ...task, phase: 'postDebugTask', token }).catch(report);
      }
    } finally {
      release(source);
    }
  }

  async function start(event, destination) {
    if (sessions.size || pending || disconnected) return false;
    const source = pending = new CancellationTokenSource();
    const token = source.token;
    const cleanups = [], posts = [];
    let started = false;
    try {
      const plan = await pick(event, token);
      if (!plan || token.isCancellationRequested) return false;
      for (const { folderUri, ref } of [
        { folderUri: plan.folderUri, ref: plan.preLaunchTask },
        ...plan.launches.map(({ folderUri, config }) => ({ folderUri, ref: config.preLaunchTask })),
      ]) {
        if (ref == null) continue;
        const pre = await runDebugTask({ folderUri, file: event.file, phase: 'preLaunchTask', ref, token });
        if (pre?.cleanup) cleanups.push(pre.cleanup);
        if (!pre || token.isCancellationRequested || disconnected) return false;
      }

      const group = plan.launches.map(launch => {
        const session = new Session({
          api, handle: ++counter, ...sources, ...launch, createExceptions: exceptions.create,
          focused: () => active === session,
          setInlineFrame: frame => {
            if (active === session) docs.inlayHints.setInlineFrame(frame);
          },
          publish: update => updateSession(session, update),
          breakpointEvent: body => breakpointEvent(session, body),
          syncSource: key => sync(session, key),
          configure: () => {
            const paths = new Set([...breakpoints.values()].map(pointGroup));
            if (session.cursor.key != null) paths.add(session.cursor.key);
            return Promise.all([...paths].map(path => sync(session, path)));
          },
          ended(launched) {
            sessions.delete(session.id);
            adapters.delete(session.handle);
            dispatch(docs.virtual.endDebugSession(session.id));
            const expired = [...breakpoints.values()].filter(bp => bp.owner === session.id).map(bp => bp.id);
            if (expired.length) dispatch(change([], expired));
            if (launched && launch.config.postDebugTask != null) {
              posts.push({ folderUri: launch.folderUri, file: event.file, ref: launch.config.postDebugTask });
            }
            if (active === session) active = undefined;
            if (sessions.size) {
              if (plan.stopAll) dispatch(stop());
              else if (!active) {
                const next = [...sessions.values()].find(other => !other.stopping);
                if (next) dispatch(focus(next));
              }
              notifySessions();
              return;
            }
            // Stop can race a slow descriptor factory. Late callbacks from
            // this group must not block a retry after the final disposal.
            if (pending === source) pending = undefined;
            notifySessions();
            publish({ kind: 'state', name: session.dto.name, status: 'idle' });
            notifyPoints();
            if (cleanups.length || posts.length) dispatch(finishGroup(cleanups, posts));
          },
        });
        sessions.set(session.id, session);
        adapters.set(session.handle, session);
        return session;
      });
      active = group[0];
      if (destination) active.cursor.begin(destination);
      started = true;
      try {
        // Register every handle first. Some inline adapters send initialized
        // synchronously, and may wait for another member before launch returns.
        const results = await Promise.all(group.map(async session => {
          try {
            return await session.start();
          } catch (error) {
            // A user can stop one launching member. Keep observing peers
            // until each finishes or fails, even when its sibling stopped.
            if (session.stopping) return false;
            throw error;
          }
        }));
        return results.every(Boolean);
      } catch (error) {
        await Promise.all(group.map(session => session.stop()));
        throw error;
      }
    } finally {
      try {
        if (!started) for (const cleanup of cleanups) await cleanup();
      } finally {
        release(source);
      }
    }
  }

  async function action(event) {
    if (event.sessionId && event.sessionId !== active?.id) return;
    switch (event.action) {
      case 'sync': {
        // A file move resynchronizes source locations only.
        const removed = [...breakpoints.values()].filter(bp => bp.type === 'source').map(bp => bp.id);
        return change(event.points.map(point), removed);
      }
      case 'restoreExceptions': return exceptions.restore(event.settings);
      case 'exception': return active?.exceptions.edit(event);
      case 'restoreFunctions': {
        const added = event.functions.filter(bp => !breakpoints.has(bp.id) && bp.functionName.trim())
          .map(bp => ({ ...bp, type: 'function' }));
        return change(added, []);
      }
      case 'dataInfo': {
        const session = active;
        if (!session?.supportsData) return;
        const bp = await chooseDataPoint(session, event, request, send);
        if (!bp || !validDataPoint(bp) || session !== active || !session.supportsData || event.context !== session.context) return;
        if (!bp.canPersist) bp.owner = session.id;
        const previous = [...breakpoints.values()].find(item => item.type === 'data' && item.owner === bp.owner &&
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
        if (existing?.type !== event.action || (existing.owner && existing.owner !== active?.id)) return;
        if (field === 'remove') return change([], [id]);
        if (field === 'functionName' && (!value || event.action === 'data')) return;
        if (!['functionName', 'condition', 'hitCondition', 'enabled'].includes(field)) return;
        const { path, ...dto } = existing;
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
        const { path, ...dto } = existing;
        return change([], [], [{ ...dto, [field]: text }]);
      }
      case 'start': return start(event);
      case 'focus': return focus(sessions.get(event.id));
      case 'stop': return stop(active?.id);
      case 'stopAll': return stop();
      case 'thread':
      case 'pauseThread':
      case 'reverseContinueThread':
      case 'continueThread': return active?.threadAction(event);
      case 'frame': return active?.selectFrame(event.id, event.context);
      case 'callStackUp':
      case 'callStackDown':
      case 'callStackTop':
      case 'callStackBottom':
      case 'callStackMore': return active?.navigate(event);
      case 'restartFrame': return active?.restartFrame(event);
      case 'runToCursor':
      case 'jumpToCursor': {
        const target = cursorLocation(active, event);
        if (!target) return;
        if (event.action === 'runToCursor' && !active && !event.context && !event.sessionId) {
          return start({ file: target.path }, target);
        }
        if (!active?.context || event.context !== active.context) return;
        if (event.action === 'runToCursor') return active.runToCursor(event.context, target);
        return active.chooseTarget(event, request, send, target);
      }
      case 'stepIntoTarget': return active?.chooseTarget(event, request, send);
      case 'variables': return active?.variables(event.id, event.context);
      case 'watch': return active?.watch(event);
      case 'setValue': return active?.setValue(event);
      case 'loadedSources':
        if (active && !active.stopping && ['paused', 'running'].includes(active.status)) return active.loaded.pick();
        return send({ type: 'message', level: 'info', text: 'Start a debug session to browse loaded sources.' });
      case 'completions': return active?.completions(event);
      case 'cancelCompletions': return active?.cancelCompletions(event.id);
      case 'repl': return active?.evaluate(event.expression, event.context);
      case 'evaluate': {
        const session = active;
        if (!session) return;
        const context = session.consoleContext;
        const answer = await request({ type: 'pick', title: 'Debug Console', placeholder: 'Evaluate expression in selected frame' });
        if (answer.ok && session === active) await session.evaluate(answer.value, context);
        return;
      }
      default: return active?.control(event.action, event.threadId, event.revision);
    }
  }

  // Command execution targets the frame focused at invocation. Native
  // actions carry their original context instead, including open menus.
  const commands = new Map(['stepBack', 'reverseContinue', 'restartFrame', 'stepIntoTarget', 'callStackTop', 'callStackBottom',
    'callStackUp', 'callStackDown'].map(name => [
    'workbench.action.debug.' + name,
    () => action({ action: name, context: active?.context, id: active?.frameId }),
  ]));
  for (const [id, name] of [['editor.debug.action.runToCursor', 'runToCursor'], ['debug.jumpToCursor', 'jumpToCursor']]) {
    commands.set(id, () => {
      const doc = docs.activeDocument();
      if (!doc) return;
      const pos = doc.activePosition ?? doc.anchor;
      return action({ action: name, context: active?.context, path: doc.path, uri: doc.uri?.toString(),
        line: (pos?.line ?? 0) + 1, column: (pos?.character ?? 0) + 1 });
    });
  }
  commands.set('editor.debug.action.showDebugHover', () => {
    if (active?.context) publish({ kind: 'showHover' });
  });
  commands.set('workbench.action.debug.showLoadedScripts', () => action({ action: 'loadedSources' }));
  commands.set('workbench.debug.action.focusRepl', () => publish({ kind: 'focusConsole' }));
  commands.set('workbench.debug.action.toggleRepl', () => publish({ kind: 'toggleConsole' }));
  commands.set('workbench.debug.panel.action.clearReplAction', () => publish({ kind: 'clearConsole' }));

  return {
    action, commands,
    hover: (...args) => active?.hover(...args),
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
        const session = sessions.get(id);
        if (!session) return;
        session.dto.name = name;
        notifySessions();
        return api.$acceptDebugSessionNameChanged(id, name);
      },
      $customDebugAdapterRequest(id, command, args) {
        const session = sessions.get(id);
        if (!session) throw new Error('Debug session ended');
        return session.request(command, args);
      },
      $appendDebugConsole(text) { publish({ kind: 'output', text }); },
      $getDebugProtocolBreakpoint: (id, bp) => sessions.get(id)?.results.get(bp),
      $registerBreakpoints(groups) {
        return change(groups.flatMap(group => {
          if (group.type === 'function') return [group];
          if (group.type !== 'sourceMulti') throw new Error('Unsupported breakpoint type: ' + group.type);
          return group.lines.map(line => ({ ...line, uri: group.uri, type: 'source' }));
        }), []);
      },
      $unregisterBreakpoints: (ids, functions = [], data = []) => change([], [...ids, ...functions, ...data]),
      $acceptDAMessage(handle, message) {
        const session = adapters.get(handle);
        if (!session) return;
        session.receive(message).catch(error => {
          if (session.stopping) return;
          if (message.event === 'initialized') dispatch(adapterFailed(session, error, true));
          else report(error);
        });
      },
      $acceptDAError(handle, _name, message) {
        const session = adapters.get(handle);
        if (!session || session.stopping) return;
        dispatch(adapterFailed(session, new Error('Debug adapter: ' + message)));
      },
      $acceptDAExit(handle, code) {
        const session = adapters.get(handle);
        if (!session || session.stopping) return;
        const text = 'Debug adapter exited' + (code == null ? '' : ' with code ' + code);
        if (pending) dispatch(adapterFailed(session, new Error(text + ' during startup')));
        else {
          if (code) publish({ kind: 'output', text });
          dispatch(session.stop(false));
        }
      },
    },
  };
}
