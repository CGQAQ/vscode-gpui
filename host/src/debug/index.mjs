import { randomUUID } from 'node:crypto';
import { say } from '../words.mjs';
import { launchReviews } from './launches.mjs';
import { launchFiles } from './launch-file.mjs';
import { loadedScripts } from './scripts.mjs';
import { restarts } from './restarts.mjs';
import { URI } from 'vs/base/common/uri.js';
import { ExecutableDebugAdapter } from 'vs/workbench/contrib/debug/node/debugAdapter.js';
import { filePath } from '../documents.mjs';
import { here, taskFiles } from '../tasks/computer.mjs';
import { fileUri, isSource, keyOf } from '../texts.mjs';
import { launchChoices, launchPath, ownLaunch, targetOf, visible } from './choices.mjs';
import { childConfiguration, launchPicker } from './configuration.mjs';
import { chooseDataPoint, dataRows, findDataPoint, memoryDataPoint, validDataPoint } from './data.mjs';
import { exceptionFilters } from './exceptions.mjs';
import { cursorLocation } from './cursor.mjs';
import { breakpointModes } from './modes.mjs';
import { debugMenus } from './menus.mjs';
import { boundPlace, merged } from './hits.mjs';
import { plain, sourcePoint, windowPoints } from './points.mjs';
import { debugTerminals } from './terminals.mjs';
import { Session } from './session.mjs';
import { GeneratedSource, generatedSources } from './generated.mjs';
import { DebugProgress } from './progress.mjs';
import { debugSources, fileSource } from './source.mjs';
import { debugVisualizers } from './visualizers.mjs';
import { Refusal, refusals } from './refusals.mjs';

/** Whether an extension of another computer brings a program that debugs. That computer chooses the one for its system. */
const bringsProgram = (extensions, type) => extensions.some(({ contributes }) => contributes?.debuggers?.some(item =>
  item?.type === type && [item, item.windows, item.osx, item.linux].some(place => place?.program || place?.runtime)));

export const startDebugging = 'workbench.action.debug.start';

/** `computer` is the one with the folder of the window. Its programs and files count for everything here. */
export function createDebug({ ext, extensions, configuration, docs, computer = here, activeFile = docs.activeFile, request, resolveInputs, resolveVariables, send, report, workspace, activate, dispatch, runDebugTask, menus, places, saveAll, saveDraft, execute, testRuns, ask, openLink, progress }) {
  const api = ext.ExtHostDebugService;
  const terminals = debugTerminals({ api, request, workspace, computer });
  const texts = taskFiles(() => docs.files);
  const providers = new Map();
  const breakpoints = new Map();
  const sessions = new Map();
  const rowMenus = debugMenus(places, sessions);
  const exceptions = exceptionFilters(sessions, update => publish(update));
  const generated = generatedSources({ sessions, docs, breakpoints, change, dispatch, sync, notifyPoints });
  const sources = debugSources({ docs, send, request, extensions, folders: () => workspace.folders, sessions, setting });
  const adapters = new Map();
  const visualizers = debugVisualizers({ api, extensions, menus, request, activate, dispatch, send, report });
  const contributions = extensions.flatMap(item => item.contributes?.debuggers || []);
  // The extension host names them a little later, and a program can start before.
  const typesOf = list => list.filter(item => item.type && (item.label || item.program || item.runtime)).map(item => item.type);
  const types = new Set(typesOf(contributions));
  /** A debugger can have a condition. */
  const isOn = item => menus.taskEnabled(item.when);
  const factories = new Map();
  // $startDASession invokes the selected factory in the Node host, including
  // inline adapters. Asking for a descriptor here would invoke it twice.
  function adapterFor(type) {
    for (const [handle, registered] of factories) if (registered === type) return handle;
    if (!(computer.far ? bringsProgram(extensions, type) : ExecutableDebugAdapter.platformAdapterExecutable(extensions, type))) {
      throw new Refusal('No debug adapter is registered for ' + type);
    }
  }
  const publish = update => {
    rowMenus.flush();
    send({ type: 'debug', update });
  };
  const launchFile = launchFiles({ workspace, computer, files: texts, contributions, isOn, providers, activate, api, request, docs, send, setting, menus, execute,
    written: () => dispatch(showLaunch()) });
  const choices = launchChoices({ workspace, computer, read: texts.read, configuration, contributions, extensions, providers, activate, api, request,
    addConfiguration: folder => folder ? launchFile.add(folder.uri) : launchFile.addToWorkspace() });
  const ownLaunches = () => JSON.stringify(ownLaunch(configuration));
  let launches = ownLaunches(), shown = 0;
  async function showLaunch(target) {
    const number = ++shown, launch = await choices.current(target);
    // The files are read again for each change. Only the last answer counts.
    if (number === shown) publish({ kind: 'launch', launch });
  }
  const pick = launchPicker({ language: () => docs.activeDocument()?.languageId, workspace, computer, contributions, types, isOn, adapterFor, request, resolveInputs, resolveVariables, activate, api, providers, sessions,
    choices, chosen: showLaunch, correct: (...file) => dispatch(launchFile.correct(...file)) });
  const orRefuse = refusals({ ask, execute, openLink });
  const modes = breakpointModes(publish);
  const scripts = loadedScripts(sessions, publish);
  const stopping = extensions.flatMap(item => item.contributes?.breakpoints || []);
  const files = windowPoints({
    contributions: stopping, debuggers: contributions, menus, breakpoints,
    active: () => active, change, sync, group: bp => pointGroup(bp),
    changedSource: path => track(Promise.all([...sessions.values()].map(session => sync(session, path, true)))), resend: () => track(resend()), notify: notifyPoints, publish,
  });
  const reviews = launchReviews({ pick, saveEditors, runDebugTask, dispatch, report, sessions });
  const groups = new Map();
  let active, counter = 0, firstSession = true;
  const restarting = restarts({
    sessions, groups, reviews, pick, begin, publish, saveEditors, changed: settle, isActive: session => active === session,
    endSessions: (session, how) => stopSessions([session], { how, gently: true }), rearm(session) {
      files.rearm(session, breakpoints.keys());
      return resend(session);
    },
  });

  // Each DAP request replaces its own set. Data, instruction and function breakpoints
  // have no source path, but must never be sent or invalidated together.
  const DATA = Symbol('data'), INSTRUCTIONS = Symbol('instructions');
  const pointGroup = bp => ({ data: DATA, instruction: INSTRUCTIONS })[bp.type] ?? bp.generated ?? bp.path;

  function resultOf(bp) {
    if (bp.owner) return active?.results.get(bp.id);
    return merged([...sessions.values()].map(session => session.results.get(bp.id)).filter(Boolean));
  }

  function notifyPoints() {
    const points = [], functions = [], data = [], instructions = [], virtual = [];
    for (const bp of breakpoints.values()) {
      const { id, path, line, character, triggeredBy, functionName, mode, enabled, condition, hitCondition, logMessage } = bp;
      if (bp.owner && bp.owner !== active?.id) continue;
      const result = resultOf(bp);
      const common = { verified: result?.verified, message: result?.message, enabled, condition, hitCondition, logMessage, mode };
      if (bp.type === 'function') functions.push({ id, functionName, ...common });
      else if (bp.type === 'data') {
        const { debugType, label, dataId, address, bytes, accessType, canPersist } = bp;
        data.push({ id, debugType, label, dataId, address, bytes, accessType, canPersist, ...common });
      } else if (bp.type === 'instruction') instructions.push({ id, address: bp.address, ...common });
      else if (bp.generated) {
        virtual.push({ id, uri: bp.generated.uri, session: bp.owner, title: bp.generated.info.title,
          line: generated.resolvedLine(bp, result), requested: line + 1, ...common });
      } else points.push({ id, path, line: line + 1, column: character > 0 ? character + 1 : undefined, triggeredBy,
        bound: boundPlace(result, character > 0 ? character + 1 : undefined),
        pending: active && !result && files.waits(active, bp) || undefined, ...common });
    }
    publish({ kind: 'points', points, functions, data, instructions, generated: virtual, activated: files.activated });
  }

  /** Send every breakpoint to every program again. */
  function resend(session) {
    const groups = new Set([...breakpoints.values()].map(pointGroup));
    const targets = session ? [session] : [...sessions.values()];
    return Promise.all(targets.flatMap(target => {
      const paths = new Set(groups);
      if (target.cursor.key != null) paths.add(target.cursor.key);
      return [...paths].map(path => sync(target, path));
    }));
  }

  // A slow response to an earlier edit cannot verify a later one.
  async function sync(session, path, sourceModified = false) {
    const { syncing, results } = session;
    if (!session.configured || session.dto.configuration.noDebug) return;
    if (path instanceof GeneratedSource && !path.live(session)) return;
    const token = {};
    syncing.set(path, token);
    let enabled = [];
    for (const point of breakpoints.values()) {
      if (pointGroup(point) !== path) continue;
      if (!point.enabled || !files.activated || files.waits(session, point)) {
        results.delete(point.id);
        continue;
      }
      if (path === DATA && (point.debugType !== session.dto.type || (point.owner && point.owner !== session.id))) continue;
      const unsupported = session.unsupported(point);
      if (unsupported) results.set(point.id, { verified: false, message: unsupported });
      else enabled.push(point);
    }
    try {
      let result, cursorIndex;
      if (typeof path === 'string' || (path && typeof path === 'object')) {
        // An adapter-owned source uses its original DAP Source as the key.
        // It cannot collide with a local path, even when labels match.
        const source = typeof path === 'string' ? fileSource(path) : path.info.source;
        const rows = enabled.map(({ line, character, condition, hitCondition, logMessage, mode }) => ({
          line: line + 1, column: character > 0 ? character + 1 : undefined,
          condition, hitCondition, logMessage, mode,
        }));
        cursorIndex = session.cursor.merge(path, rows);
        try {
          result = await session.request('setBreakpoints', { source, breakpoints: rows, lines: rows.map(row => row.line), sourceModified });
        } catch (error) {
          if (!(path instanceof GeneratedSource)) throw error;
          if (session.stopping || syncing.get(path) !== token) return;
          for (const point of enabled) results.set(point.id, { verified: false, message: error.message });
          notifyPoints();
          if (cursorIndex != null) throw error;
          return;
        }
      } else if (path === DATA ? session.supportsData : path ? session.supportsInstructions : session.supportsFunctions) {
        const kind = path === DATA ? 'Data' : path ? 'Instruction' : 'Function';
        let rows = enabled.map(({ functionName: name, condition, hitCondition }) => ({ name, condition, hitCondition }));
        if (path === INSTRUCTIONS) {
          rows = enabled.map(({ instructionReference, offset, condition, hitCondition, mode }) =>
            ({ instructionReference, offset, condition, hitCondition, mode }));
        } else if (path === DATA) {
          const all = await dataRows(session, enabled);
          if (session.stopping || syncing.get(path) !== token) return;
          for (const { point, row, message } of all) if (!row) results.set(point.id, { verified: false, message });
          rows = all.flatMap(({ row }) => row ?? []);
          enabled = all.filter(({ row }) => row).map(({ point }) => point);
        }
        try {
          result = await session.request('set' + kind + 'Breakpoints', { breakpoints: rows });
        } catch (error) {
          if (session.stopping || syncing.get(path) !== token) return;
          // A rejected breakpoint must not tear down an otherwise valid
          // launch. Some adapters reject the whole list instead of one row.
          for (const point of enabled) results.set(point.id, { verified: false, message: error.message });
          session.publish({ kind: 'output', text: kind + ' breakpoints rejected: ' + error.message });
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
        if (!session.cursor.installing && !binding?.verified) session.publish({ kind: 'output',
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

  // A program that goes on has to know the breakpoints as they are now.
  let changing;
  function track(done) {
    let timer;
    const slow = new Promise(resolve => { timer = setTimeout(resolve, 1000); });
    const known = Promise.all([changing, Promise.race([done.catch(() => {}), slow])]).then(() => {
      clearTimeout(timer);
      if (changing === known) changing = undefined;
    });
    changing = known;
    return done;
  }
  function change(...rows) { return track(applyChange(...rows)); }

  /** `later` leaves it to the next save to tell the programs. */
  async function applyChange(added, removed, changed = [], later = false) {
    changed = [...changed, ...files.unlink(removed, changed)];
    const rearmed = changed.filter(bp => breakpoints.get(bp.id)?.triggeredBy !== bp.triggeredBy).map(bp => bp.id);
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
      const bp = { ...dto };
      if (bp.type === 'source') {
        const uri = URI.revive(bp.uri);
        if (uri.scheme === 'debug') {
          bp.generated = generated.resolve(uri);
          if (!bp.generated) throw new Error('Generated source is no longer available.');
          bp.owner = bp.generated.owner;
        } else bp.path = isSource(keyOf(uri)) ? keyOf(uri) : filePath(uri);
      }
      changedGroup(bp);
      breakpoints.set(dto.id, bp);
    }
    if (!later) for (const session of sessions.values()) {
      for (const path of affected(session)) session.syncing.delete(path);
      files.rearm(session, rearmed);
      for (const id of removed) session.results.delete(id);
      for (const bp of changed) session.results.delete(bp.id);
    }
    notifyPoints();
    // Extensions do not know breakpoints on instructions.
    const known = rows => rows.filter(row => row.type !== 'instruction');
    await api.$acceptBreakpointsDelta({ added: known(added), removed, changed: known(changed) });
    if (later) return;
    await Promise.all([...sessions.values()].flatMap(session => affected(session).map(path => sync(session, path))));
  }

  const point = ({ id, column, ...row }, virtual) => sourcePoint(row, virtual?.info.uri);

  function updateContext() {
    const status = active?.status;
    const state = status === 'paused' ? 'stopped' : status === 'starting' ? 'initializing' : status ?? 'inactive';
    menus.setDebugContext(state, active?.supportsStepBack ?? false, active?.dto.configuration.type);
  }

  // Only an explicit DebugConsoleMode.MergeWithParent shares output.
  // Resolve the nearest live owner on each event. A surviving child gets
  // its own console when the parent ends, including in nested session trees.
  function consoleOwner(session) {
    while (groups.get(session)?.mergeConsole) {
      const parent = sessions.get(session.dto.parent);
      if (!parent) break;
      session = parent;
    }
    return session.id;
  }

  function notifySessions() {
    updateContext();
    publish({
      kind: 'sessions', selected: (active ?? restarting.active())?.id,
      sessions: [...sessions.values(), ...restarting.rows()].map(session => {
        const { id, label, reason, loaded, attached, detaches, suspends } = session;
        const status = sessions.has(id) ? session.status : 'starting';
        const group = groups.get(session);
        return { id, name: label, status, reason: session.stopWords ?? reason, loadedSources: loaded.available(), console: consoleOwner(session),
          attached, detaches, suspends, conditions: session.supportsConditions, ...sessions.has(id) && rowMenus.session(session),
          group: group.id, groupName: group.name, stopAll: group.stopAll,
          parent: sessions.has(group.parent) ? group.parent : undefined, managed: group.managed,
          ...group.presentation, noDebug: session.dto.configuration.noDebug === true,
          unverified: files.unverified(session.dto.configuration.type) };
      }),
    });
  }

  function setting(key, language) {
    const { defaults, userLocal, workspace } = configuration;
    const values = defaults.merge(userLocal, workspace);
    return (language ? values.override(language) : values).getValue(key);
  }

  /** The program should be the one on the screen. */
  async function saveEditors() {
    const mode = setting('debug.saveBeforeStart', docs.activeDocument()?.languageId);
    if (mode === 'none') return;
    await saveAll();
    if (mode !== 'nonUntitledEditorsInActiveGroup') await saveDraft();
  }

  // Nothing tells this program about a screen reader, only the setting does.
  function showsLazy() {
    const mode = setting('debug.autoExpandLazyVariables');
    return mode === 'on' || (mode === 'auto' && setting('editor.accessibilitySupport') === 'on');
  }

  function updateSession(session, update) {
    if (update.kind === 'revealDebugView') {
      if (session !== active || session.dto.configuration.noDebug || groups.get(session)?.presentation.suppressDebugView) return;
      const mode = setting('debug.openDebug') ?? 'openOnDebugBreak';
      if (update.breakpoint ? mode === 'openOnDebugBreak' :
        mode === 'openOnSessionStart' || (firstSession && mode === 'openOnFirstSessionStart')) {
        publish({ kind: 'revealDebugView' });
      }
      return;
    }
    if (update.kind === 'sources') return scripts.changed();
    if (update.kind === 'sourceSupport' || update.kind === 'state') scripts.look(session);
    if (update.kind === 'sourceSupport' || update.kind === 'sessionSupport') return notifySessions();
    if (['sourceRemoved', 'consoleValues'].includes(update.kind)) return publish(update);
    if (update.kind === 'state' || rowMenus.changes(session)) notifySessions();
    if (update.kind === 'threads' && session === active) updateContext();
    if (update.kind === 'output') {
      session.hasOutput = true;
      if (sessions.has(session.id)) publish({ ...update, session: session.id, console: consoleOwner(session) });
    } else if (session === active) {
      publish(update);
    }
  }

  // Keep activation order independently of the stable order in the sidebar.
  // When a launch ends, return to the most recently focused surviving session.
  const recent = new Set();
  function select(session) {
    active?.blur();
    active = session;
    recent.delete(session);
    recent.add(session);
    notifyPoints();
  }

  function focus(session) {
    if (!session || session === active || session.stopping) return;
    select(session);
    return session.focus();
  }

  function focusConsole(id) {
    // A wrapper may have no running code itself. Prefer a paused child
    // sharing its console, but never cross into a separate child console.
    const owner = sessions.get(id);
    if (!owner || consoleOwner(owner) !== id || (active && consoleOwner(active) === id)) return;
    const children = [...sessions.values()].filter(session =>
      session !== owner && !session.stopping && consoleOwner(session) === id);
    return focus(children.find(session => session.status === 'paused') ?? children[0] ?? owner);
  }

  function root(session) {
    for (;;) {
      const parent = sessions.get(groups.get(session)?.parent);
      if (!parent) return session;
      session = parent;
    }
  }

  async function selectSession(event) {
    // The toolbar has one place for a program and its sub-sessions.
    const onlyRoots = event.isToolbar && !showsChildren();
    const choice = await reviews.review(undefined, async token => {
      const running = [...sessions.values()].filter(session => !session.stopping && (!onlyRoots || root(session) === session));
      const current = active && onlyRoots ? root(active) : active;
      // A wrapper with compact children labels those children in the picker
      // instead of taking another row. The wrapper remains a real session
      // for stop, focus, console ownership and the extension API.
      const headers = new Set(running.filter(s => groups.get(s).presentation.compact).map(s => s.dto.parent));
      const available = running.filter(s => !headers.has(s.id));
      const items = available.map((session, handle) => {
        const group = groups.get(session);
        const parent = sessions.get(group.parent)?.label;
        const state = session.status === 'paused' ? say('Paused') : session.status === 'starting' ? say('Starting') : say('Running');
        const description = [session === current && say('Active'), state, group.name, !group.presentation.compact && parent]
          .filter(Boolean).join(' · ');
        return { label: session.label, description, group: group.presentation.compact ? parent : undefined, handle };
      });
      items.push({ label: say('Start a New Debug Session'), handle: available.length });
      const answer = await request({ type: 'pick', title: say('Select Debug Session'),
        placeholder: say('Search debug sessions by name'), items }, token);
      if (!answer.ok || !Number.isInteger(answer.value) || token.isCancellationRequested) return;
      // Resolve against the original session IDs. A newly started adapter
      // must never inherit the selection of a session that has since closed.
      return answer.value === available.length ? 'start' : available[answer.value]?.id;
    });
    if (choice === 'start') return start({ ...event, browses: true, startedByUser: true });
    const chosen = choice && sessions.get(choice);
    if (!chosen) return;
    // A parent that runs no code itself stands for the child that waits.
    const paused = onlyRoots && chosen.status !== 'paused' &&
      [...sessions.values()].find(session => root(session) === chosen && session.status === 'paused');
    return focus(paused || chosen);
  }

  function dependents(session) {
    const result = [];
    for (const [other, group] of groups) {
      if (group.managed && group.parent === session.id) result.push(other);
    }
    return result;
  }

  /** `gently`: the programs may clean up first, if they can hear that they should end. */
  function stopSessions(targets, { disconnected, how, gently = false } = {}) {
    const chosen = new Set(targets), stopping = new Set(chosen);
    for (const session of stopping) {
      reviews.cancel(session.id);
      if (!how?.restart) reviews.cancel(session);
      const group = groups.get(session);
      // The end of one is the end of all, but only once. The next time counts for one.
      if (group?.stopAll && !group.isEnding && !how?.restart) {
        group.isEnding = true;
        for (const member of group.members) stopping.add(member);
      }
      // Those of a program that hears it end together with it.
      if (!(gently && session.hears)) for (const child of dependents(session)) stopping.add(child);
    }
    return Promise.all([...stopping].map(session => {
      const own = chosen.has(session) ? how : undefined;
      return gently ? session.end(own) : session.stop(session !== disconnected, own);
    }));
  }

  /** Whether the toolbar treats sub-sessions like other ones. */
  const showsChildren = () => setting('debug.showSubSessionsInToolBar') === true;

  /** A managed subsession leaves its fate to its parent. */
  function manager(session) {
    while (groups.get(session)?.managed && !showsChildren()) {
      const parent = sessions.get(session.dto.parent);
      if (!parent) break;
      session = parent;
    }
    return session;
  }

  /**
   * Tests end with their run, not with their program. So the first Stop cancels
   * the run, and its end stops the program. A second one goes to the program.
   */
  const asked = new WeakSet();
  function leaveToRun(session) {
    const run = groups.get(session)?.testRun;
    if (!run || asked.has(session) || !testRuns.isLive(run)) return false;
    asked.add(session);
    dispatch(testRuns.cancel(run));
    return true;
  }
  testRuns.onEnd(run => {
    const left = [...sessions.values()].filter(session => groups.get(session)?.testRun === run);
    if (left.length) dispatch(stopSessions(left, { gently: true }));
  });

  function stop(id, { wholeGroup = false, how } = {}) {
    if (!id) {
      reviews.cancel();
      return stopSessions([...sessions.values()].filter(session => !leaveToRun(session)), { gently: true });
    }
    const between = restarting.find(id);
    if (between) return reviews.cancel(between);
    const session = sessions.get(id);
    if (!session) return;
    const owner = manager(session);
    const chosen = wholeGroup ? [...groups.get(owner).members] : [owner];
    return stopSessions(how ? chosen : chosen.filter(session => !leaveToRun(session)), { how, gently: true });
  }

  /** Without a running program this starts one, as in Code - OSS. */
  function restart(id, event) {
    const session = sessions.get(id);
    const run = session && groups.get(manager(session))?.testRun;
    if (run) return testRuns.again(run);
    if (session) return orRefuse(() => restarting.restart(manager(session)));
    if (!sessions.size && !restarting.rows().length) return start({ ...event, startedByUser: true });
  }

  // Failure of a new adapter cannot roll back unrelated launches. A transport
  // that has already disconnected must not receive another disconnect request.
  async function adapterFailed(session, error, configuring = false) {
    const group = groups.get(session);
    // Other members of a group outlive one that cannot start again.
    const targets = !session.isAgain && (configuring || group.starting) ? group.members : [session];
    await stopSessions(targets, { disconnected: configuring ? undefined : session });
    throw error;
  }

  function ended(session, group, launched, file) {
    sessions.delete(session.id);
    scripts.changed();
    adapters.delete(session.handle);
    groups.delete(session);
    recent.delete(session);
    group.members.delete(session);
    reviews.cancel(session.id);
    dispatch(docs.virtual.endDebugSession(session.id));
    const expired = [...breakpoints.values()].filter(bp => bp.owner === session.id).map(bp => bp.id);
    if (expired.length) dispatch(change([], expired));
    if (launched && session.dto.configuration.postDebugTask != null) {
      group.posts.push({ session, folderUri: session.dto.folderUri, file, ref: session.dto.configuration.postDebugTask });
    }
    const restarts = restarting.has(session);
    if (restarts) groups.set(session, group);
    const cascade = dependents(session).filter(other => !other.stopping);
    if (cascade.length) dispatch(stopSessions(cascade));
    if (!group.members.size && !group.restarting.size) dispatch(reviews.finish(group));
    if (active === session) active = undefined;
    if (sessions.size && !active && !restarts) {
      const next = [...recent].reverse().find(other => !other.stopping)
        ?? [...sessions.values()].find(other => !other.stopping);
      if (next) dispatch(focus(next));
    }
    notifySessions();
    if (restarts) {
      if (restarting.wasActive(session)) publish({ kind: 'state', name: session.label, status: 'starting' });
    } else if (!sessions.size && !restarting.rows().length) allEnded(session);
  }

  function allEnded(session) {
    if (setting('debug.openExplorerOnEnd') === true) publish({ kind: 'showExplorer' });
    if (setting('debug.console.closeOnEnd') === true) publish({ kind: 'hideConsole' });
    publish({ kind: 'state', name: session.dto.name, status: 'idle' });
    exceptions.current()?.publish();
    notifyPoints();
  }

  /** A restart is over. Without a new program its session ends only now. */
  function settle(session, group, isGone) {
    if (!group.members.size && !group.restarting.size) dispatch(reviews.finish(group));
    if (!isGone) return;
    groups.delete(session);
    const next = !active && [...recent].reverse().find(other => !other.stopping);
    if (next) dispatch(focus(next));
    notifySessions();
    if (!sessions.size && !restarting.rows().length) allEnded(session);
  }

  // Display names must distinguish repeated launches without changing the
  // configuration or the extension's DebugSession.name.
  function label(session) {
    const taken = new Set([...sessions.values()].filter(other => other !== session).map(other => other.label));
    session.instance = 1;
    while (taken.has(session.label)) session.instance++;
  }

  function start(event, destination) {
    return orRefuse(() => reviews.start(event, (group, launches) => begin(event, group, launches, { destination })));
  }

  async function begin(event, group, launches, { destination, replaces } = {}) {
    const members = launches.map(launch => {
      const session = new Session({
        api, send, computer, menus: rowMenus, visualizers, terminals, generated, handle: ++counter, ...sources, ...launch, createExceptions: exceptions.create,
        focused: () => active === session,
        claim() {
          if (active === session || active?.status === 'paused' || session.stopping) return false;
          select(session);
          return true;
        },
        setInlineFrame: frame => {
          if (active === session) docs.inlayHints.setInlineFrame(frame);
        },
        startChild: args => start({
          requested: childConfiguration(session.dto, args, computer.platform), folderUri: session.dto.folderUri,
          options: { parentSessionID: session.id }, file: activeFile(),
        }),
        complain: report,
        progress: new DebugProgress({ ...progress, name: contributions.find(({ type, label }) => type === launch.config.type && label)?.label ?? launch.config.type }),
        again: data => dispatch(orRefuse(() => restarting.restart(session, data))),
        publish: update => updateSession(session, update),
        breakpointEvent: body => breakpointEvent(session, body),
        registerModes: list => modes.register(session.dto.type, list),
        syncSource: key => sync(session, key),
        changing: () => changing,
        pointHit: (ids, frame) => files.hit(session, ids, frame),
        showsLazy,
        configure: () => resend(session),
        ended: launched => ended(session, group, launched, event.file),
      });
      if (group.parent) session.dto.parent = group.parent;
      group.testRun ??= groups.get(sessions.get(group.parent))?.testRun;
      session.isAgain = !!replaces;
      restarting.remember(session, launch, event);
      label(session);
      group.id ??= session.id;
      group.members.add(session);
      groups.set(session, group);
      sessions.set(session.id, session);
      adapters.set(session.handle, session);
      return session;
    });
    const takesFocus = !replaces || restarting.wasActive(replaces) || !active;
    if (replaces) {
      groups.delete(replaces);
      restarting.replaced(replaces);
      publish({ kind: 'restarted', from: replaces.id, to: members[0].id });
    }
    if (active && takesFocus) {
      dispatch(api.$acceptStackFrameFocus(undefined));
      dispatch(api.$acceptDebugSessionActiveChanged(undefined));
    }
    if (takesFocus) select(members[0]);
    if (destination) active.cursor.begin(destination);
    try {
      // Inline adapters can send initialized synchronously and can wait
      // for a peer to start. Register every handle before invoking them.
      const results = await Promise.all(members.map(async session => {
        try {
          if (!await session.start()) return false;
          // A declined review or failed launch cannot consume the first
          // session. Showing the panel must not move keyboard focus.
          const { defaults, userLocal, workspace } = configuration;
          const mode = session.dto.configuration.internalConsoleOptions ||
            defaults.merge(userLocal, workspace).getValue('debug.internalConsoleOptions');
          if (mode === 'openOnSessionStart' || (firstSession && mode === 'openOnFirstSessionStart')) {
            publish({ kind: 'revealConsole' });
          }
          firstSession = false;
          return true;
        } catch (error) {
          if (session.stopping) return false;
          // Its last lines may say more.
          if (session.hasOutput) publish({ kind: 'revealConsole' });
          throw replaces ? error : new Refusal(error.message, { link: error.link, isTold: error.showUser === false });
        }
      }));
      return results.every(Boolean);
    } catch (error) {
      await stopSessions(replaces ? members : group.members);
      throw error;
    } finally {
      group.starting = false;
    }
  }

  async function action(event) {
    if (event.sessionId && event.sessionId !== active?.id) {
      // Only stopping works while a program starts again.
      const stops = ['stop', 'stopGroup', 'disconnect', 'disconnectAndSuspend'].includes(event.action);
      return stops && restarting.find(event.sessionId) ? stop(event.sessionId) : undefined;
    }
    switch (event.action) {
      // A file move resynchronizes source locations only.
      case 'sync': return files.restore(event.points);
      case 'points': return files.apply(event);
      case 'move': return files.move(event);
      case 'activate': return files.activate(event.value === true);
      case 'locations': return files.locations(event);
      case 'restoreExceptions': return exceptions.restore(event.settings);
      case 'exception': return exceptions.current(active)?.edit(event);
      case 'exceptionMode': {
        const value = await modes.pick('exception', request);
        return value && exceptions.current(active)?.edit({ ...event, field: 'mode', value });
      }
      case 'toggleExceptionBreakpoints': return exceptions.current(active)?.choose(request);
      case 'mode': {
        const target = breakpoints.get(event.id)?.type;
        const mode = await modes.pick(target, request);
        const bp = mode && breakpoints.get(event.id);
        return bp && ['source', 'instruction'].includes(target) ? change([], [], [{ ...plain(bp), mode }]) : undefined;
      }
      case 'toggleInstruction': {
        const { reference, offset, address } = event;
        // A debugger can have a new reference for the same place.
        const old = [...breakpoints.values()].find(bp => bp.type === 'instruction' && bp.address === address);
        if (old) return change([], [old.id]);
        const isWoken = files.wake();
        await change([{ id: randomUUID(), type: 'instruction', instructionReference: reference, offset: offset || undefined,
          address, enabled: true }], []);
        return isWoken ? resend() : undefined;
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
        if (!bp || !validDataPoint(bp) || session !== active || !session.supportsData || event.context !== session.context) return;
        if (!bp.canPersist) bp.owner = session.id;
        const previous = findDataPoint([...breakpoints.values()], bp);
        if (previous) {
          if (previous.enabled) return;
          return action({ action: 'data', id: previous.id, field: 'enabled' });
        }
        return change([bp], []);
      }
      case 'memoryPoint': {
        const session = active;
        if (!session?.supportsDataBytes) return;
        const bp = await memoryDataPoint(session, event, request, send);
        const old = event.id && breakpoints.get(event.id);
        if (!bp || !validDataPoint(bp) || (event.id && old?.type !== 'data')) return;
        const twin = findDataPoint([...breakpoints.values()], bp);
        if (twin && twin !== old) return twin.enabled ? undefined : action({ action: 'data', id: twin.id, field: 'enabled' });
        // Another place in memory is another breakpoint, but it stops for the same reason.
        const { condition, hitCondition, enabled = true } = old || {};
        return change([{ ...bp, condition, hitCondition, enabled }], old ? [old.id] : []);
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
        if (field === 'functionName' && (!value || event.action === 'data')) return;
        if (!['functionName', 'condition', 'hitCondition', 'enabled'].includes(field)) return;
        const { path, ...dto } = existing;
        const next = field === 'enabled' ? !existing.enabled : value;
        return change([], [], [{ ...dto, [field]: next }]);
      }
      case 'removeGenerated':
      case 'revealGenerated': return generated.action(active, event);
      case 'edit':
      case 'toggle': {
        const virtual = event.uri != null ? generated.resolveEditor(active, event) : undefined;
        if (event.uri != null ? !virtual : typeof event.path !== 'string') return;
        const existing = [...breakpoints.values()].find(bp => virtual
          ? bp.generated === virtual && generated.resolvedLine(bp, active.results.get(bp.id)) === event.line
          : bp.path === event.path && bp.line === event.line - 1);
        // A live adapter event can relocate the point while the edit picker
        // is open even if the virtual document itself has not changed.
        if (virtual && 'expectedId' in event && (existing?.id ?? null) !== event.expectedId) return;
        if (event.action === 'toggle') return existing ? change([], [existing.id]) : change([point(event, virtual)], []);
        const { field, value } = event;
        if (!['condition', 'hitCondition', 'logMessage'].includes(field) || typeof value !== 'string') return;
        const text = value.trim() ? value : undefined;
        if (!existing) return text ? change([point({ ...event, [field]: text }, virtual)], []) : undefined;
        if (existing[field] === text) return;
        // Preserve the extension-side SourceBreakpoint ID and its other fields.
        return change([], [], [{ ...plain(existing), [field]: text }]);
      }
      case 'start': return start({ ...event, startedByUser: true });
      case 'run': return start({ ...event, startedByUser: true, options: { noDebug: true } });
      case 'selectSession': return selectSession(event);
      case 'stopGroup': return active && stop(active.id, { wholeGroup: true });
      case 'restart': return restart(active?.id, event);
      case 'disconnect': return disconnect(active);
      case 'disconnectAndSuspend': return disconnect(active, true);
      case 'configure': return launchFile.open(active?.dto.folderUri, active?.dto.name ?? event.name);
      case 'launch': return showLaunch(event.recent);
      case 'chooseLaunch': return chooseLaunch(event);
      case 'addConfiguration': return addConfiguration();
      case 'focus': return focus(sessions.get(event.id));
      case 'focusConsole': return focusConsole(event.id);
      case 'stop': return stop(active?.id);
      case 'stopAll': return stop();
      case 'thread':
      case 'pauseThread':
      case 'terminateThread':
      case 'reverseContinueThread':
      case 'continueThread': return active?.threadAction(event);
      case 'row': return sessions.get(event.session)?.rowAction(event);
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
      case 'variables':
        if (event.id > 0) return active?.variables(event.id, event.context);
        return visualizers.children(event);
      case 'visualize': return visualizers.choose(event);
      case 'editVisualization': return visualizers.edit(event);
      case 'resetVisualization': return visualizers.reset(event);
      case 'watch': return active?.watch(event);
      case 'setValue': return active?.setValue(event);
      case 'lazy': return active?.showLazy(event);
      case 'copyValue': return active?.copyValue(event);
      case 'disassemble': return active?.disassemble(event);
      case 'readMemory': return active?.readMemory(event);
      case 'writeMemory': return active?.writeMemory(event);
      case 'loadedSources':
        if (active && !active.stopping && ['paused', 'running'].includes(active.status)) return active.loaded.pick();
        return send({ type: 'message', level: 'info', text: 'Start a debug session to browse loaded sources.' });
      case 'scripts': return scripts.watch(event.value === true);
      case 'openScript': return sessions.get(event.session)?.loaded.open(event.id, { pinned: event.pinned, preserveFocus: event.preserveFocus });
      case 'completions': return active?.completions(event);
      case 'cancelCompletions': return active?.cancelCompletions(event.id);
      case 'repl': return active?.evaluate(event.expression, event.context);
      case 'consoleValues': {
        const session = sessions.get(event.session);
        if (session) return session.console.open(event);
        const { console, line, id } = event;
        const text = "No debugger available, can not send 'variables'";
        return publish({ kind: 'consoleValues', console, line, parent: id,
          items: [{ name: '', value: text, reference: 0, failed: true }] });
      }
      case 'openSource': return sources.openPrinted(event);
      case 'locate': return sources.locate(event.session ? sessions.get(event.session) : active, event.id);
      case 'evaluate': {
        const session = active;
        if (!session) return;
        const context = session.consoleContext;
        const answer = await request({ type: 'pick', title: say('Debug Console'), placeholder: 'Evaluate expression in selected frame' });
        if (answer.ok && session === active) await session.evaluate(answer.value, context);
        return;
      }
      default: return active?.control(event.action, event);
    }
  }

  /** Choose what the title of Run and Debug starts. Something that a debugger finds itself starts at once. */
  async function chooseLaunch({ file }) {
    const found = await reviews.review(undefined, async token => choices.choose(visible(await choices.fromFiles(workspace.folders)), {
      browses: true, placeholder: 'Choose the configuration to start next' }, token));
    if (found?.isDynamic) {
      return start({ file, requested: found.config, wanted: targetOf(found), folderUri: found.folder.uri, startedByUser: true });
    }
    if (found) await showLaunch(targetOf(found));
  }

  /** `uri` is a launch.json. Without it the one of the last program is the right one. */
  function addConfiguration(uri) {
    const folder = workspace.folders.find(folder => fileUri(launchPath(folder)).toString() === uri);
    return launchFile.add(folder?.uri ?? active?.dto.folderUri);
  }

  /** End debugging and let the program run. */
  function disconnect(session, suspend = false) {
    if (!session) return;
    if (suspend ? manager(session).suspends : manager(session).detaches) {
      return stop(session.id, { how: { leave: true, suspend } });
    }
    return send({ type: 'message', level: 'info', text: suspend
      ? 'This debugger cannot leave the program suspended.' : 'This debugger cannot leave the program running.' });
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
  const launch = (requested, noDebug, browses) =>
    start({ file: activeFile(), requested, browses, fills: !!requested && typeof requested === 'object', startedByUser: true, options: { noDebug } });
  commands.set(startDebugging, options => launch(options?.config, options?.noDebug));
  commands.set('workbench.action.debug.run', () => launch(undefined, true));
  commands.set('workbench.action.debug.selectandstart', (_, options) => launch(undefined, options?.noDebug, true));
  commands.set('debug.startFromConfig', requested => start({ file: activeFile(), requested }));
  commands.set('workbench.action.debug.selectDebugSession', () => selectSession({ file: activeFile() }));
  commands.set('workbench.action.debug.focusProcess', session =>
    focus(sessions.get(typeof session === 'string' ? session : session?.id)));
  // VS Code passes call stack menu context as the second argument. A stale
  // target must not fall through to a different, newly focused program.
  commands.set('workbench.action.debug.stop', (_, context) => {
    if (typeof context?.sessionId === 'string') return sessions.has(context.sessionId) && stop(context.sessionId);
    return stop(active?.id);
  });
  const target = context => typeof context?.sessionId === 'string' ? sessions.get(context.sessionId) : active;
  commands.set('workbench.action.debug.restart', (_, context) => context && !target(context) ? undefined
    : restart(target(context)?.id, { file: activeFile() }));
  commands.set('workbench.action.debug.disconnect', (_, context) => disconnect(target(context)));
  commands.set('workbench.action.debug.disconnectAndSuspend', (_, context) => disconnect(target(context), true));
  commands.set('workbench.action.debug.terminateThread', (_, context) => target(context)?.endThread(context?.threadId));
  commands.set('workbench.action.debug.configure', () => launchFile.open(active?.dto.folderUri, active?.dto.name));
  commands.set('debug.addConfiguration', addConfiguration);
  commands.set('editor.debug.action.stepIntoTargets', () => action({ action: 'stepIntoTarget', context: active?.context }));
  commands.set('workbench.action.debug.continue', (_, context) => {
    const session = typeof context?.sessionId === 'string' ? sessions.get(context.sessionId) : active;
    return session?.continueFromContext(context?.threadId);
  });
  commands.set('editor.debug.action.showDebugHover', () => {
    if (active?.context) publish({ kind: 'showHover' });
  });
  commands.set('workbench.action.debug.showLoadedScripts', () => action({ action: 'loadedSources' }));
  commands.set('workbench.action.debug.selectRepl', session => session?.id ? focusConsole(session.id) : publish({ kind: 'selectConsole' }));
  for (const [name, kind] of [['selectDebugConsole', 'selectConsole'], ['nextConsole', 'nextConsole'], ['prevConsole', 'prevConsole']]) {
    commands.set('workbench.action.debug.' + name, () => publish({ kind }));
  }
  commands.set('workbench.debug.action.focusRepl', () => publish({ kind: 'focusConsole' }));
  commands.set('workbench.debug.action.toggleRepl', () => publish({ kind: 'toggleConsole' }));
  commands.set('workbench.debug.panel.action.clearReplAction', () => publish({ kind: 'clearConsole' }));
  commands.set('repl.action.copyAll', () => publish({ kind: 'copyConsole' }));

  return {
    /** Debuggers of extensions that came later. */
    add(list) {
      const more = list.flatMap(item => item.contributes?.debuggers || []);
      contributions.push(...more);
      for (const type of typesOf(more)) types.add(type);
      stopping.push(...list.flatMap(item => item.contributes?.breakpoints || []));
      sources.add(list);
      files.refreshLanguages();
      if (more.length) dispatch(showLaunch());
    },
    action, commands, refreshLanguages: files.refreshLanguages,
    /** Whether the message with this number was about a debugger. */
    cancelProgress: id => [...sessions.values()].some(session => session.progress.cancel(id)),
    hover: (...args) => active?.hover(...args),
    /** The user saved a file. A new configuration shows at once. */
    saved(path) {
      void files.saved(path);
      if (path === (workspace.configuration && keyOf(workspace.configuration)) || workspace.folders.some(folder => launchPath(folder) === path)) dispatch(showLaunch());
    },
    /** The settings of the user can have configurations too. */
    settingsChanged() {
      const now = ownLaunches();
      if (now !== launches) dispatch(showLaunch());
      launches = now;
    },
    isActive: () => !!active,
    addWatch: expression => publish({ kind: 'addWatch', expression }),
    cancelReviews() { reviews.cancel(); },
    /** The extension host with these debuggers has ended. */
    lost(handles) {
      for (const handle of handles) this.service.$acceptDAError(handle, 'Error', 'Extension host shut down');
    },
    shutdown() { reviews.shutdown(); return stopSessions(sessions.values()); },
    service: {
      ...visualizers.service,
      $registerDebugTypes(debugTypes) {
        types.clear();
        for (const type of debugTypes) types.add(type);
      },
      $sessionCached(id) {
        const session = sessions.get(id);
        if (session) session.cached = true;
      },
      $registerDebugAdapterDescriptorFactory(type, handle) { factories.set(handle, type); },
      $unregisterDebugAdapterDescriptorFactory(handle) { factories.delete(handle); },
      $registerDebugConfigurationProvider(type, trigger, provide, resolve, substituted, handle) {
        providers.set(handle, { type, initial: trigger === 1 && provide, dynamic: trigger === 2 && provide, resolve, substituted });
      },
      $unregisterDebugConfigurationProvider(handle) { providers.delete(handle); },
      $startDebugging: (folderUri, requested, options) => start({ folderUri, requested, options, file: activeFile(),
        saves: typeof options?.suppressSaveBeforeStart === 'boolean' ? !options.suppressSaveBeforeStart : undefined }),
      $stopDebugging: id => stop(id),
      $setDebugSessionName(id, name) {
        const session = sessions.get(id);
        if (!session) return;
        session.dto.name = name;
        label(session);
        scripts.changed();
        notifySessions();
        return api.$acceptDebugSessionNameChanged(session.wire, name);
      },
      $customDebugAdapterRequest(id, command, args) {
        const session = sessions.get(id);
        if (!session) throw new Error('Debug session ended');
        return session.request(command, args);
      },
      $appendDebugConsole(output) { active?.console.print({ output }); },
      $getDebugProtocolBreakpoint: (id, bp) => sessions.get(id)?.results.get(bp),
      async $registerBreakpoints(groups) {
        const removed = [];
        const points = groups.flatMap(group => {
          if (group.type === 'function') return [group];
          if (group.type !== 'sourceMulti') throw new Error('Unsupported breakpoint type: ' + group.type);
          const uri = URI.revive(group.uri);
          // Code OSS registers an optimistic local copy before the RPC.
          // Roll it back when its source/session has already expired.
          if (uri.scheme === 'debug' && !generated.resolve(uri)) {
            removed.push(...group.lines.map(line => line.id));
            return [];
          }
          return group.lines.map(line => ({ ...line, uri, type: 'source' }));
        });
        const isWoken = points.some(bp => bp.type === 'source') && files.wake();
        await change(points, removed);
        if (isWoken) await resend();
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
        if (groups.get(session).starting) dispatch(adapterFailed(session, new Error(text + ' during startup')));
        else {
          if (code) updateSession(session, { kind: 'output', text });
          dispatch(session.stop(false));
        }
      },
    },
  };
}
