// The upstream Node host runs executable and inline adapters. This endpoint
// owns the DAP client sequence, request lifetimes and the native view model.
import { randomUUID } from 'node:crypto';
import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { say } from '../words.mjs';
import { exceptionInfo } from './exception-info.mjs';
import { disassemble, readMemory } from './instructions.mjs';
import { completionArgs, consoleItems, consoleTriggers } from './console.mjs';
import { hostLanguage } from '../localization.mjs';
import { Changes } from './changes.mjs';
import { ConsoleLines } from './console-lines.mjs';
import { Threads } from './threads.mjs';
import { inlineScopes } from './inline-values.mjs';
import { hoverMarkdown } from './hover.mjs';
import { Lists, describe, isReadOnly, remark, resolveLazy } from './values.mjs';
import { sourceInfo, sourceName, sourcePath } from './source.mjs';
import { cursorLocation, RunToCursor } from './cursor.mjs';
import { failureOf } from './refusals.mjs';
import { pickDebugTarget } from './step-target.mjs';

const PAGE_SIZE = 50;
/** A program may take its time to end. */
const NO_LIMIT = 2 ** 31 - 1;
/** So long a program that starts again has for its last words. */
const LAST_WORDS = 300;
const MAX_FRAMES = 1000;
/** After these a frame shows even if the debugger says that it does not matter. */
const PLANNED = ['breakpoint', 'step', 'function breakpoint'];
const words = text => typeof text === 'string' && text.trim() ? text.toWellFormed().slice(0, 1024) : undefined;

export class Session {
  #seq = 0;
  #pending = new Map();
  #reverseLaunches = 0;
  #epoch = 0;
  #stopping = false;
  #stopped;
  /** Somebody has asked the program to end. */
  #asked = false;
  #ended = Promise.withResolvers();
  #started = false;
  status = 'starting';
  results = new Map();
  syncing = new Map();
  #configured = false;
  #settled = Promise.withResolvers();
  #initialized = false;
  #launchSent = false;
  #launched = false;
  #pauseId;
  #threads = new Threads(this);
  #transition = 0;
  #exception;
  #thread;
  #frame;
  #dataSource;
  #pendingTarget;
  #resuming = new WeakSet();
  #completion;
  #hover;
  #scopeLoad;
  #frames = [];
  #more = false;
  #sources = new Map();
  #localSources = new Map();
  #capabilities = {};
  #variables = new Map();
  #changes = new Changes();
  #lists = new Lists((command, args) => this.request(command, args));
  #scopes = new Map();
  #watches = new Map();
  #memoryIds = new Map();
  #granularities = new Map();

  // Adapter references and frame IDs can be reused at the very next stop.
  // An editor opened before stepping must never write into a later frame.
  get context() {
    if (this.#pauseId && !this.#stopping && this.#frame != null) return this.id + ':' + this.#epoch;
  }


  get frameId() { return this.#frame; }
  get dataToken() { return this.#dataSource?.token; }
  get supportsStepBack() { return this.#capabilities.supportsStepBack === true; }
  get supportsRestart() { return this.#capabilities.supportsRestartRequest === true; }
  get endsThreads() { return this.#capabilities.supportsTerminateThreadsRequest === true; }
  get attached() { return this.dto.configuration.request === 'attach'; }
  /** Whether the program can go on after debugging ends. An attached one always does. */
  get detaches() { return this.attached || this.#capabilities.supportTerminateDebuggee === true; }
  get suspends() { return this.detaches && this.#capabilities.supportSuspendDebuggee === true; }
  get supportsConditions() { return this.#capabilities.supportsConditionalBreakpoints === true; }
  get supportsData() { return !!this.#capabilities.supportsDataBreakpoints; }
  get supportsDataBytes() { return this.supportsData && this.#capabilities.supportsDataBreakpointBytes === true; }
  get supportsInstructions() { return this.#capabilities.supportsInstructionBreakpoints === true; }
  get supportsFunctions() { return !!this.#capabilities.supportsFunctionBreakpoints; }
  get supportsLocations() { return this.configured && !!this.#capabilities.supportsBreakpointLocationsRequest; }

  /** Why the debugger can't have this breakpoint, in the words of VS Code. */
  unsupported(point) {
    const kind = say('Breakpoints of this type are not supported by the debugger');
    if (point.type === 'data') {
      if (!this.supportsData) return say('Data breakpoints not supported by this debug type');
      if (point.logMessage || point.mode) return kind;
    }
    if (point.type === 'instruction' && !this.supportsInstructions) return say('Instruction breakpoints not supported by this debug type');
    if (point.type === 'function') {
      if (!this.supportsFunctions) return say('Function breakpoints not supported by this debug type');
      // DAP FunctionBreakpoint has no logMessage or mode. Never turn such
      // an extension breakpoint into an unconditional stop.
      if (point.logMessage || point.mode) return kind;
      if (!point.functionName?.trim()) return 'This breakpoint has no function';
    }
    if (point.condition && !this.#capabilities.supportsConditionalBreakpoints) return kind;
    if (point.hitCondition && !this.#capabilities.supportsHitConditionalBreakpoints) return kind;
    if (point.logMessage && !this.#capabilities.supportsLogPoints) return kind;
  }

  /** The epoch from which on the console evaluates at the same place. */
  #place = 0;

  constructor({ api, send, computer, menus, visualizers, terminals, generated, handle, config, folderUri, scope, publish, focused, claim, setInlineFrame, startChild, complain, again, showsLazy, configure, syncSource, changing, breakpointEvent, pointHit, revealSource, registerModes, createLoadedSources, createExceptions, progress, ended }) {
    this.api = api;
    this.progress = progress;
    // The one that the program runs on.
    this.computer = computer;
    this.menus = menus;
    this.terminals = terminals;
    this.generated = generated;
    this.visualizers = visualizers;
    this.handle = handle;
    this.scope = scope;
    this.publish = publish;
    this.focused = focused;
    this.claim = claim;
    this.setInlineFrame = setInlineFrame;
    this.startChild = startChild;
    this.complain = complain;
    this.again = again;
    this.configure = configure;
    this.cursor = new RunToCursor(syncSource);
    this.changing = changing;
    this.breakpointEvent = breakpointEvent;
    this.pointHit = pointHit;
    this.showsLazy = showsLazy;
    this.revealSource = revealSource;
    this.registerModes = registerModes;
    this.loaded = createLoadedSources(this);
    this.ended = ended;
    this.dto = {
      id: randomUUID(), type: config.type, name: config.name || config.type,
      folderUri, configuration: config,
    };
    this.exceptions = createExceptions(this);
    this.console = new ConsoleLines(this, send);
  }

  /** Whether escape sequences are styles. A debugger that says nothing means only its output. */
  isStyled(otherwise) {
    const styled = this.#capabilities.supportsANSIStyling;
    return typeof styled === 'boolean' ? styled : otherwise;
  }

  get id() { return this.dto.id; }
  get wire() { return this.cached ? this.id : this.dto; }
  get label() {
    const base = this.scope ? this.dto.name + ' (' + this.scope + ')' : this.dto.name;
    return this.instance > 1 ? base + ' (' + this.instance + ')' : base;
  }
  get stopping() { return this.#stopping; }
  get configured() { return this.#configured && !this.#stopping; }
  /** Settles once breakpoints can be sent, or when the session ends before that. */
  get settled() { return this.#settled.promise; }

  #state(status, reason) {
    this.status = status;
    this.reason = reason;
    this.publish({ kind: 'state', name: this.label, status, reason, words: this.stopWords, exception: this.#exception?.id });
    this.#publishConsole();
    this.#publishException();
    this.#publishThreads();
  }

  get #singleThread() { return this.#capabilities.supportsSingleThreadExecutionRequests === true; }

  #publishThreads() {
    if (!this.#stopping) this.#threads.publish(this.#thread, this.#singleThread);
  }

  async #refreshThreads() {
    if (await this.#threads.refresh()) this.#publishThreads();
  }

  #focusThread() {
    if (this.focused() && !this.#stopping && this.#thread != null) {
      return this.api.$acceptStackFrameFocus({ kind: 'thread', sessionId: this.id, threadId: this.#thread });
    }
  }

  #publishException() {
    const stop = this.#exception;
    if (stop && this.focused() && !this.#stopping) {
      const pending = this.#capabilities.supportsExceptionInfoRequest === true && !stop.loaded;
      this.publish({ kind: 'exceptionInfo', session: this.id, stop: stop.id, pending, info: stop.info });
    }
  }

  // An exception belongs to a single stop, even when the user selects
  // another frame or another member of a compound while the request runs.
  async #loadException() {
    const stop = this.#exception;
    if (!stop || this.#thread == null || this.#capabilities.supportsExceptionInfoRequest !== true) return;
    const generation = ++stop.generation;
    const current = () => !this.#stopping && this.#exception === stop && stop.generation === generation;
    try {
      const result = await this.request('exceptionInfo', { threadId: this.#thread }, 10000);
      if (!current()) return;
      if (!result || typeof result !== 'object') throw new Error('No exception details returned');
      stop.info = exceptionInfo(stop.event, result);
      stop.loaded = true;
    } catch (error) {
      if (!current()) return;
      stop.info = exceptionInfo(stop.event, undefined, error.message);
      stop.loaded = true;
    }
    this.#publishException();
  }

  // A background adapter can pause, resume and hit breakpoints without
  // changing the extension host's active stack item or the selected editor.
  blur() {
    this.visualizers.clear(this);
    this.setInlineFrame(undefined);
    this.#hover?.cancel();
    this.cancelCompletions();
    this.loaded.cancel();
    this.#pendingTarget?.source.cancel();
    this.#dataSource?.cancel();
  }

  async focus() {
    this.#state(this.status, this.reason);
    this.exceptions.publish();
    this.#publishDataSupport();
    await this.api.$acceptStackFrameFocus(undefined);
    if (!this.focused() || this.#stopping) return;
    await this.api.$acceptDebugSessionActiveChanged(this.#started ? this.wire : undefined);
    if (this.focused() && this.context) await this.selectFrame(this.#frame);
    else await this.#focusThread();
  }

  request(command, args = {}, timeout = 30000) {
    if (this.#stopping && command !== 'disconnect') return Promise.reject(new Error('Debug session ended'));
    const seq = ++this.#seq;
    return new Promise((resolve, reject) => {
      const finish = (err, value) => {
        this.#pending.delete(seq);
        clearTimeout(timer);
        if (err) reject(err);
        else resolve(value);
      };
      // A parent adapter can defer its launch response until the user has
      // reviewed a child, terminal or task. Leave disconnect and normal controls
      // bounded so Stop remains responsive during that review.
      const deadline = () => {
        if (this.#reverseLaunches && ['launch', 'attach', 'configurationDone'].includes(command)) {
          timer = setTimeout(deadline, timeout);
        } else finish(new Error('Debug adapter timed out on ' + command));
      };
      let timer = setTimeout(deadline, timeout);
      this.#pending.set(seq, finish);
      this.api.$sendDAMessage(this.handle, { type: 'request', command, seq, arguments: args }).catch(finish);
    });
  }

  async start() {
    this.#state('starting');
    this.publish({ kind: 'revealDebugView' });
    await this.api.$startDASession(this.handle, this.dto);
    if (this.#stopping) {
      await this.api.$stopDASession(this.handle);
      return false;
    }
    const capabilities = await this.request('initialize', {
      clientID: 'code-gpui', clientName: 'Code GPUI', adapterID: this.dto.type, locale: hostLanguage(),
      linesStartAt1: true, columnsStartAt1: true, pathFormat: 'path', supportsVariableType: true, supportsVariablePaging: true,
      supportsRunInTerminalRequest: true, supportsArgsCanBeInterpretedByShell: true, supportsStartDebuggingRequest: true,
      supportsMemoryReferences: true, supportsMemoryEvent: true, supportsInvalidatedEvent: true, supportsProgressReporting: true,
      supportsANSIStyling: true,
    });
    this.#capabilities = capabilities ?? {};
    this.registerModes(this.#capabilities.breakpointModes);
    this.exceptions.capabilities(this.#capabilities);
    this.loaded.capability(this.#capabilities.supportsLoadedSourcesRequest === true);
    this.#publishDataSupport();
    if (this.#stopping) return false;
    this.#started = true;
    await this.api.$acceptDebugSessionStarted(this.wire);
    if (this.focused() && !this.#stopping) await this.api.$acceptDebugSessionActiveChanged(this.wire);
    if (this.#stopping) return false;
    const config = this.dto.configuration;
    // Some adapters send initialized before launch. Others defer the launch
    // response until configurationDone, so the two must be able to overlap.
    this.#launchSent = true;
    const launch = this.request(config.request, config).then(() => { this.#launched = true; });
    await Promise.all([launch, this.#configureIfReady()]);
    if (!this.#pauseId && !this.#stopping) {
      this.#state('running');
      void this.#refreshThreads();
    }
    return !this.#stopping;
  }

  async #configureIfReady() {
    if (!this.#launchSent || !this.#initialized || this.#configured || this.#stopping) return;
    this.#configured = true;
    this.#settled.resolve();
    await this.configure();
    await this.exceptions.sync();
    if (this.#capabilities.supportsConfigurationDoneRequest) await this.request('configurationDone');
  }

  async receive(message) {
    if (message.type === 'response') {
      const failure = message.success ? null : failureOf(message);
      // Nobody waits for the answers to some requests. The start has a dialog of its own.
      if (failure?.showUser && !['initialize', 'launch', 'attach'].includes(message.command)) this.complain(failure);
      this.#pending.get(message.request_seq)?.(failure, message.body);
      return;
    }
    if (this.#stopping) return;
    if (message.type === 'request') {
      let failure = 'Unsupported reverse request';
      let body;
      if (message.command === 'runInTerminal' && this.#launchSent) {
        this.#reverseLaunches++;
        try {
          ({ body, message: failure } = await this.terminals.run(this, message.arguments));
        } catch (error) {
          failure = error.message || 'The debug terminal could not start.';
        } finally {
          this.#reverseLaunches--;
        }
      } else if (message.command === 'startDebugging') {
        this.#reverseLaunches++;
        try {
          failure = await this.startChild(message.arguments) ? undefined : 'Failed to start debugging';
        } catch (error) {
          failure = error.message || 'Failed to start debugging';
        } finally {
          this.#reverseLaunches--;
        }
      }
      if (this.#stopping) return;
      return this.api.$sendDAMessage(this.handle, {
        type: 'response', seq: ++this.#seq, request_seq: message.seq,
        command: message.command, success: !failure, message: failure, body,
      });
    }
    const body = message.body ?? {};
    switch (message.event) {
      case 'initialized':
        this.#initialized = true;
        return this.#configureIfReady();
      case 'output':
        if (body.category !== 'telemetry') this.console.print(body);
        break;
      case 'stopped':
        // Restore even for unrelated stops. A slow adapter must not block
        // loading scopes or focusing the new thread.
        void this.cursor.clear().catch(error => {
          if (!this.#stopping) this.publish({ kind: 'output', text: 'Could not restore breakpoints: ' + error.message });
        });
        return this.#stopAt(body);
      case 'continued': return this.#continued(body);
      case 'exited': this.publish({ kind: 'output', text: 'Process exited with code ' + body.exitCode }); break;
      // The adapter knows best what is left of the program.
      case 'terminated': {
        this.#ended.resolve();
        // Somebody who wants the end doesn't get a new start.
        return body.restart && !this.#asked ? this.again(body.restart) : this.stop(true, { leave: true });
      }
      case 'loadedSource': return this.loaded.changed(body);
      case 'thread': {
        this.#threads.changed(body);
        const update = this.#reconcile();
        void this.#refreshThreads();
        return update;
      }
      case 'process':
      case 'module': break;
      case 'progressStart': return this.progress.start(body, progressId => this.#cancelWork(progressId));
      case 'progressUpdate': return this.progress.update(body);
      case 'progressEnd': return this.progress.end(body.progressId);
      case 'invalidated': return this.#invalidated(body.areas);
      case 'memory':
        this.publish({ kind: 'memoryChanged', reference: String(body.memoryReference), offset: body.offset || 0, count: body.count || 0 });
        break;
      case 'breakpoint': return this.exceptions.breakpoint(body) || this.breakpointEvent(body);
      case 'capabilities': {
        const changed = ['supportsDataBreakpoints', 'supportsDataBreakpointBytes', 'supportsFunctionBreakpoints',
          'supportsInstructionBreakpoints', 'supportsConditionalBreakpoints', 'supportsHitConditionalBreakpoints', 'supportsLogPoints'].some(key =>
          body.capabilities?.[key] !== undefined && this.#capabilities[key] !== body.capabilities[key]);
        const hadInfo = this.#capabilities.supportsExceptionInfoRequest === true;
        if (body.capabilities?.supportsEvaluateForHovers !== undefined &&
            body.capabilities.supportsEvaluateForHovers !== this.#capabilities.supportsEvaluateForHovers) {
          this.#hover?.cancel();
          if (this.context) this.publish({ kind: 'clearHover' });
        }
        Object.assign(this.#capabilities, body.capabilities);
        this.registerModes(body.capabilities?.breakpointModes);
        if (body.capabilities?.supportsCompletionsRequest !== undefined ||
            body.capabilities?.completionTriggerCharacters !== undefined) this.#publishConsole();
        if (['supportsRestartFrame', 'supportsStepInTargetsRequest', 'supportsGotoTargetsRequest', 'supportsDisassembleRequest',
          'supportsReadMemoryRequest', 'supportsWriteMemoryRequest']
          .some(key => body.capabilities?.[key] !== undefined)) {
          if (this.#pendingTarget && !this.#capabilities[this.#pendingTarget.capability]) this.#pendingTarget.source.cancel();
          this.#publishFrameSupport();
        }
        if (['supportsSingleThreadExecutionRequests', 'supportsStepBack', 'supportsTerminateThreadsRequest']
          .some(key => body.capabilities?.[key] !== undefined)) this.#publishThreads();
        if (['supportTerminateDebuggee', 'supportSuspendDebuggee'].some(key => body.capabilities?.[key] !== undefined)) {
          this.publish({ kind: 'sessionSupport' });
        }
        if (this.#exception && hadInfo !== (this.#capabilities.supportsExceptionInfoRequest === true)) {
          if (hadInfo) {
            this.#exception.generation++;
            this.#exception.info = exceptionInfo(this.#exception.event);
            this.#publishException();
          } else void this.#loadException();
        }
        this.loaded.capability(this.#capabilities.supportsLoadedSourcesRequest === true);
        if (changed) {
          this.#publishDataSupport();
          if (!this.supportsData) this.#dataSource?.cancel();
        }
        const filtersChanged = ['exceptionBreakpointFilters', 'supportsExceptionFilterOptions', 'supportsConfigurationDoneRequest']
          .some(key => body.capabilities?.[key] !== undefined) && this.exceptions.capabilities(this.#capabilities);
        if (changed && this.configured) await this.configure();
        if (filtersChanged && this.configured) await this.exceptions.sync();
        break;
      }
      default: await this.api.$acceptDebugSessionCustomEvent(this.wire, message);
    }
  }

  #invalidateFrame(quiet = false) {
    if (!quiet) {
      this.#place = this.#epoch + 1;
      this.cancelCompletions();
    }
    this.visualizers.clear(this);
    this.#scopes.clear();
    this.setInlineFrame(undefined);
    this.#scopeLoad = undefined;
    this.#hover?.cancel();
    this.loaded.cancel();
    this.#pendingTarget?.source.cancel();
    this.#dataSource?.dispose(true);
    this.#dataSource = undefined;
    return ++this.#epoch;
  }

  #clearFrame() {
    this.#invalidateFrame();
    this.#pauseId = undefined;
    this.#exception = undefined;
    this.#frames = [];
    this.#more = false;
    this.#sources.clear();
    this.#localSources.clear();
    this.#frame = undefined;
    this.#thread = undefined;
    this.#variables.clear();
    this.#lists.clear();
    this.#watches.clear();
  }

  #continued({ threadId, allThreadsContinued }, before) {
    this.#transition++;
    this.#threads.continued(threadId, allThreadsContinued !== false, before);
    return this.#reconcile();
  }

  // An unrelated thread may continue or exit without changing this
  // frame's watches, exception details, activeStackItem or selection.
  async #reconcile() {
    if (this.#thread == null || this.#threads.stops.has(this.#thread)) {
      this.#publishThreads();
      return;
    }
    if (this.#threads.firstPaused != null) return this.#showThread(this.#threads.firstPaused);
    this.#clearFrame();
    this.#state('running');
    if (this.focused()) await this.api.$acceptStackFrameFocus(undefined);
  }

  async #stopAt({ reason, threadId, text, description, allThreadsStopped, preserveFocusHint, hitBreakpointIds }) {
    const transition = ++this.#transition;
    // Ask for the breakpoints that waited for this one before the program can go on.
    if (hitBreakpointIds) void this.#pointHit(hitBreakpointIds);
    const known = Number.isSafeInteger(threadId);
    if (!known) {
      await this.#threads.refresh();
      if (this.#stopping || transition !== this.#transition) return;
      threadId = this.#threads.first;
      if (threadId == null) return;
    }
    const event = { text, description };
    const stop = { reason: typeof reason === 'string' ? reason.slice(0, 256) : 'Paused' };
    stop.words = words(description)?.slice(0, 256) ?? (reason && stop.reason !== 'Paused' ? say`Paused on ${stop.reason}` : say('Paused'));
    stop.byInstruction = reason === 'instruction breakpoint' ||
      (reason === 'step' && this.#granularities.get(threadId) === 'instruction');
    if (reason === 'exception') {
      stop.exception = { id: transition, event, info: exceptionInfo(event), generation: 0 };
    }
    this.#threads.stopped(threadId, stop, allThreadsStopped === true);
    if (known) void this.#refreshThreads();
    if (preserveFocusHint && this.#thread !== threadId && this.#threads.stops.has(this.#thread)) {
      this.#publishThreads();
      return;
    }
    // It comes to the front if nothing else is paused there.
    if (!preserveFocusHint && this.claim()) {
      this.exceptions.publish();
      this.#publishDataSupport();
      await this.api.$acceptDebugSessionActiveChanged(this.#started ? this.wire : undefined);
      if (this.#stopping || transition !== this.#transition) return;
    }
    // A focus change replays the paused state, but only a fresh breakpoint
    // can automatically reveal Run and Debug.
    if (reason === 'breakpoint') this.publish({ kind: 'revealDebugView', breakpoint: true });
    await this.#showThread(threadId, { stopped: true });
    if (!hitBreakpointIds && reason === 'breakpoint' && transition === this.#transition) {
      await this.#pointHit(undefined, this.#frames[0]);
    }
  }

  async #pointHit(ids, frame) {
    try {
      await this.pointHit(ids, frame);
    } catch (error) {
      if (!this.#stopping) this.publish({ kind: 'output', text: 'Could not set waiting breakpoints: ' + error.message });
    }
  }

  /** The debugger has new values or frames although the program did not go on. */
  async #invalidated(areas) {
    if (!this.context) return;
    const wanted = Array.isArray(areas) && areas.length ? areas : ['all'];
    if (!['threads', 'stacks', 'all'].some(area => wanted.includes(area))) {
      return this.selectFrame(this.#frame, this.context, { quiet: true });
    }
    void this.#refreshThreads();
    await this.#showThread(this.#thread, { quiet: true });
  }

  async #showThread(thread, { stopped = false, quiet = false } = {}) {
    const stop = this.#threads.stops.get(thread);
    if (!stop || this.#stopping) return;
    this.#clearFrame();
    const epoch = this.#pauseId = this.#epoch;
    this.#thread = thread;
    this.#exception = stop.exception;
    this.#state('paused', stop.reason);
    // Optional details must never block stack navigation, scopes or stepping.
    void this.#loadException();
    await this.#focusThread();
    if (epoch !== this.#epoch) return;
    if (!await this.#loadFrames(stop.levels ?? PAGE_SIZE) || epoch !== this.#epoch) return;
    const frame = this.#frames.find(frame => frame.id === stop.frame) ?? this.#topFrame(stop);
    if (frame) await this.selectFrame(frame.id, undefined, { stopped, quiet });
  }

  /** The first frame with something to show. */
  #topFrame({ reason, byInstruction }) {
    return this.#frames.find(frame => (byInstruction && frame.instruction) ||
      ((frame.path || frame.uri) && (PLANNED.includes(reason) || !frame.skip))) ?? this.#frames[0];
  }

  // A different frame, thread, or a newer page can retire a pending
  // response. Never append its handles to the new stop's source table.
  async #loadFrames(levels) {
    const epoch = this.#epoch;
    const startFrame = this.#frames.length;
    const current = () => epoch === this.#epoch && startFrame === this.#frames.length;
    const paged = this.#capabilities.supportsDelayedStackTraceLoading === true;
    const args = { threadId: this.#thread };
    if (paged) Object.assign(args, { startFrame, levels });
    let trace;
    try {
      trace = await this.request('stackTrace', args);
    } catch (error) {
      if (current()) throw error;
      return false;
    }
    if (!current()) return false;
    const seen = new Set(this.#frames.map(f => f.id));
    for (const frame of trace.stackFrames || []) {
      if (this.#frames.length >= MAX_FRAMES || seen.has(frame.id)) break;
      seen.add(frame.id);
      const source = sourceInfo(frame.source, this.id);
      if (source) this.#sources.set(frame.id, source);
      const path = source ? undefined : sourcePath(frame.source?.path, this.computer);
      if (path) this.#localSources.set(path, frame.source);
      const hint = frame.presentationHint, label = hint === 'label';
      const quiet = ['deemphasize', 'subtle'].includes(hint ?? frame.source?.presentationHint);
      this.#frames.push({
        id: frame.id, name: frame.name, skip: label || quiet, quiet, label,
        canRestart: frame.canRestart !== false && !label && hint !== 'subtle',
        path, place: words(frame.source?.name) ?? (path || source ? undefined : words(sourceName(frame.source?.path, this.computer))), origin: words(frame.source?.origin), hasColumn: frame.column > 0,
        uri: source?.uri.toString(), sourceName: source?.title,
        line: Math.max(1, frame.line || 1), column: Math.max(1, frame.column || 1),
        endLine: frame.endLine || undefined, endColumn: frame.endColumn || undefined,
        instruction: frame.instructionPointerReference || undefined,
      });
    }
    this.#more = paged && this.#frames.length < MAX_FRAMES && this.#frames.length >= startFrame + levels &&
      (trace.totalFrames == null || trace.totalFrames > this.#frames.length);
    return true;
  }

  async navigate({ action, context }) {
    if (!context || context !== this.context) return;
    const count = this.#frames.length;
    const index = this.#frames.findIndex(frame => frame.id === this.#frame);
    const up = action === 'callStackUp';
    const down = action === 'callStackDown';
    const more = action === 'callStackMore';
    const bottom = action === 'callStackBottom' || (up && !this.#frames.slice(0, index).some(f => !f.skip));
    const advance = down && !this.#frames.slice(index + 1).some(f => !f.skip);
    if (this.#more && (bottom || advance || more)) {
      const levels = Math.min(bottom ? MAX_FRAMES : PAGE_SIZE, MAX_FRAMES - count);
      if (!await this.#loadFrames(levels) || context !== this.context || !this.focused()) return;
    }
    const frames = this.#frames;
    let target;
    if (more) target = frames[count];
    else if (bottom) target = frames.findLast(f => !f.skip);
    else if (up) target = frames.slice(0, index).findLast(f => !f.skip);
    else if (down) target = frames.slice(index + 1).find(f => !f.skip);
    if (!more) target ??= frames.find(f => !f.skip);
    await this.selectFrame(target?.id ?? this.#frame, context, { reveal: true });
  }

  // A loadedSource event can retire an outstanding stack-frame source
  // request without changing the paused frame, scopes or watch context.
  replaceFrameSource(reference, next) {
    const pending = this.#pendingTarget;
    if (pending?.location?.source.sourceReference === reference) pending.source.cancel();
    let previous;
    for (const [id, source] of this.#sources) {
      if (source.source.sourceReference !== reference) continue;
      previous = source;
      if (next) this.#sources.set(id, next);
      else this.#sources.delete(id);
      const frame = this.#frames.find(frame => frame.id === id);
      frame.uri = next?.uri.toString();
      frame.sourceName = next?.title;
    }
    return previous;
  }

  localSource(path) { return this.#localSources.get(path); }

  sourceForUri(uri) {
    return [...this.#sources.values()].find(source => source.uri.toString() === uri);
  }

  /**
   * The window takes the focus only for a program that just stopped, and stays
   * where it is if only the values are new.
   */
  async selectFrame(id, context, { reveal = false, stopped = false, quiet = false } = {}) {
    if (context != null && context !== this.context) return;
    const frame = this.#frames.find(frame => frame.id === id);
    if (!this.#pauseId || !frame) return;
    const epoch = this.#invalidateFrame(quiet);
    this.#frame = id;
    const stop = this.#threads.stops.get(this.#thread);
    stop.frame = id;
    stop.levels = Math.max(PAGE_SIZE, this.#frames.length);
    this.#variables.clear();
    this.#lists.clear();
    this.#changes.begin();
    this.#watches.clear();
    this.menus.begin();
    this.publish({ kind: 'stack', frames: this.#frames.map(frame => ({ ...frame, menu: this.menus.frame(frame) })), selected: id, context: this.context, more: this.#more, reveal, stopped, quiet,
      byInstruction: stopped && stop.byInstruction });
    this.#publishFrameSupport();
    if (!quiet) this.#publishConsole();
    if (this.focused()) await this.api.$acceptStackFrameFocus({
      kind: 'stackFrame', sessionId: this.id, threadId: this.#thread, frameId: id,
    });
    if (epoch !== this.#epoch) return;
    const source = this.#sources.get(id);
    // A slow source request must never delay scopes, Watch or stepping.
    this.#scopeLoad = this.#loadScopes(id, epoch);
    this.#showInlineFrame();
    await Promise.all([
      source && !quiet && !(stopped && stop.byInstruction && frame.instruction) && this.revealSource(this, source, frame, () => this.#sources.get(id) === source, stopped),
      this.#scopeLoad,
    ]);
  }

  async #loadScopes(id, epoch) {
    const { scopes = [] } = await this.request('scopes', { frameId: id });
    if (epoch !== this.#epoch) return;
    this.#lists.learn(scopes);
    for (const [index, { name, variablesReference, expensive }] of scopes.entries()) {
      this.#scopes.set(variablesReference, { name, variablesReference, expensive });
      this.#changes.name(variablesReference, ['scope', name, index].join('\0'));
    }
    this.publish({ kind: 'variables', parent: 0, items: scopes.map(scope => ({
      name: scope.name, value: '', reference: scope.variablesReference,
    })) });
    const locals = scopes.find(scope => !scope.expensive && scope.variablesReference);
    if (locals) await this.variables(locals.variablesReference);
    return scopes;
  }

  // The inlay layer owns viewport, document, settings and provider lifetimes.
  // These closures capture one suspended frame, including frame ID zero.
  #showInlineFrame() {
    const frame = this.#frames.find(f => f.id === this.#frame);
    const context = this.context;
    if (!frame?.path || !context || !this.focused()) return;
    const current = () => context === this.context && this.focused() &&
      !this.#resuming.has(this.#threads.stops.get(this.#thread));
    const request = async (command, args, token) => {
      if (!current() || token.isCancellationRequested) return;
      const result = this.request(command, args);
      const seq = this.#seq;
      const cancel = token.onCancellationRequested(() => this.#cancelRequest(seq));
      try { return await result; }
      finally { cancel.dispose(); }
    };
    this.setInlineFrame({
      ...frame, context, current,
      evaluate: (expression, token) => request('evaluate', { expression, context: 'watch', frameId: frame.id }, token),
      scopes: async token => {
        const all = await this.#scopeLoad?.catch(() => []);
        if (!all || !current() || token.isCancellationRequested) return [];
        const result = [];
        for (const scope of inlineScopes(all, frame)) {
          const variablesReference = scope.variablesReference;
          let variables = this.#variables.get(variablesReference);
          if (!variables) {
            variables = await this.#lists.inside(variablesReference, (command, args) => request(command, args, token)).catch(() => undefined);
            if (!current() || token.isCancellationRequested) return [];
            if (!variables) continue;
            this.#variables.set(variablesReference, variables);
          }
          result.push({ scope, variables });
        }
        return result;
      },
    });
  }

  async variables(reference, context) {
    if (!this.#pauseId || !reference || (context != null && context !== this.context)) return;
    const epoch = this.#epoch;
    let visible = await this.#lists.inside(reference).catch(error => [remark(error.message)]);
    if (epoch !== this.#epoch) return;
    if (this.showsLazy()) {
      visible = this.#lists.learn(await Promise.all(visible.map(v => resolveLazy(this.#ask, v).catch(() => v))));
      if (epoch !== this.#epoch) return;
    }
    this.#publishValues(reference, this.#changes.inside(reference, visible));
  }

  #ask = (command, args) => this.request(command, args);

  /** The user wants to see one value that takes the debugger an extra step. */
  async showLazy({ context, parent, index }) {
    const values = context && context === this.context && this.#variables.get(parent);
    const value = values && values[index];
    if (!value) return;
    const real = await resolveLazy(this.#ask, value);
    // Another answer for the same values can have come first.
    if (context !== this.context || this.#variables.get(parent)?.[index] !== value) return;
    this.#lists.learn([real]);
    this.#publishValues(parent, this.#variables.get(parent).with(index, real));
  }

  /** A debugger that can prepares the whole value for the clipboard. */
  async copyValue({ context, view, expression, value }) {
    if (typeof expression !== 'string') return;
    if (view === 'console' && (!context || context !== this.consoleContext || !this.#capabilities.supportsClipboardContext)) {
      return this.publish({ kind: 'copy', text: value });
    }
    if (view !== 'console' && (!context || context !== this.context)) return;
    let text = value;
    try {
      const reply = await this.request('evaluate', { expression, frameId: this.#frame,
        context: this.#capabilities.supportsClipboardContext ? 'clipboard' : view === 'watch' ? 'watch' : 'variables' });
      if (typeof reply?.result === 'string') text = reply.result;
    } catch {
      // The text in the list is still worth copying.
    }
    this.publish({ kind: 'copy', text });
  }

  #publishValues(reference, visible) {
    this.#variables.set(reference, visible);
    const readsMemory = this.#capabilities.supportsReadMemoryRequest;
    const isStyled = this.isStyled(false);
    const items = visible.map(v => ({
      name: v.name, ...describe(v, isStyled), editable: !!this.#variableRequest(reference, v),
      menu: this.menus.variable(this, v, readsMemory), watchMenu: this.menus.watched(this, v, 'variable', readsMemory),
    }));
    if (this.focused()) this.visualizers.decorate(this, reference, items, visible, this.#thread,
      this.#scopes.has(reference), readsMemory);
    this.publish({ kind: 'variables', parent: reference, items });
  }

  get threadCount() { return this.#threads.size; }
  /** What the window says about the stop, such as "Paused on breakpoint". */
  get stopWords() { return this.status === 'paused' ? this.#threads.stops.get(this.#thread)?.words : undefined; }

  get frameCount() { return this.#frames.length; }
  get hasMoreFrames() { return this.#more; }

  /** Whether a thread waits, if there is such a thread. */
  threadStopped(id) {
    return [...this.#threads.ids()].includes(id) ? this.#threads.stops.has(id) : undefined;
  }

  frameRow(id) {
    const index = this.#frames.findIndex(frame => frame.id === id), frame = this.#frames[index];
    return frame && { frame, index, thread: this.#thread,
      source: this.#sources.get(id)?.source ?? this.#localSources.get(frame.path) };
  }

  /** A value and what it belongs to. A watched expression stands alone, and its values name it. */
  valueRow(parent, index, expression) {
    const readsMemory = this.#capabilities.supportsReadMemoryRequest;
    const watched = expression != null ? this.#watches.get(expression)?.value : undefined;
    if (parent == null) return watched && { value: watched, readsMemory };
    const value = this.#variables.get(parent)?.[index];
    if (!value) return;
    const own = this.#lists.own(parent);
    if (watched?.variablesReference === own) return { value, container: { expression }, readsMemory };
    let container = this.#scopes.get(parent);
    for (const values of container ? [] : this.#variables.values()) {
      const { name, value, type, evaluateName, memoryReference } = values.find(v => (v.part ?? v.variablesReference) === parent) ?? {};
      if (name != null) container = { name, variablesReference: own, memoryReference, value, type, evaluateName };
    }
    return { value, container, readsMemory };
  }

  #variableRequest(parent, variable) {
    if (!variable || isReadOnly(variable.presentationHint)) return;
    if (this.#capabilities.supportsSetVariable) {
      return ['setVariable', { variablesReference: this.#lists.own(parent), name: variable.name }];
    }
    if (this.#capabilities.supportsSetExpression && variable.evaluateName) {
      return ['setExpression', { frameId: this.#frame, expression: variable.evaluateName }];
    }
  }

  async watch({ context, expression }) {
    if (!context || context !== this.context || typeof expression !== 'string' || !expression.trim()) return;
    const token = {}, path = ['watch', expression].join('\0');
    this.#watches.set(expression, token);
    let item;
    try {
      const found = await resolveLazy(this.#ask,
        await this.request('evaluate', { expression, frameId: this.#frame, context: 'watch' }));
      if (context !== this.context || this.#watches.get(expression) !== token) return;
      const response = this.#changes.look(path, found);
      this.#lists.learn([response]);
      item = {
        name: expression, ...describe({ ...response, evaluateName: undefined }, this.isStyled(false)), evaluated: true,
        editable: !!this.#capabilities.supportsSetExpression && !isReadOnly(response.presentationHint),
        watchMenu: this.menus.watched(this, response, 'expression', this.#capabilities.supportsReadMemoryRequest),
      };
      token.value = { ...response, name: expression, value: response.result, evaluateName: expression };
    } catch (error) {
      item = { name: expression, value: error.message, reference: 0, failed: true };
    }
    if (context !== this.context || this.#watches.get(expression) !== token) return;
    if (item.failed) this.#changes.look(path, item);
    token.editable = item.editable;
    token.evaluated = item.evaluated;
    this.publish({ kind: 'watch', context, item });
  }

  #publishDataSupport() {
    this.publish({ kind: 'dataSupport', supported: this.supportsData, bytes: this.supportsDataBytes });
  }

  /** The ID of some bytes stays the same while the program runs. */
  memoryInfo(address, bytes) {
    if (!this.supportsDataBytes) return Promise.reject(new Error(say('Session does not support breakpoints with bytes')));
    const key = address + '+' + bytes;
    let info = this.#memoryIds.get(key);
    if (!info) {
      info = this.request('dataBreakpointInfo', { name: address, bytes, asAddress: true });
      this.#memoryIds.set(key, info);
      const forget = () => this.#memoryIds.delete(key);
      info.then(info => { if (!info?.dataId) forget(); }, forget);
    }
    return info;
  }

  async dataInfo({ context, parent, name }) {
    if (!this.supportsData || !context || context !== this.context) return;
    const watch = this.#watches.get(name);
    if (parent == null ? !watch?.evaluated : !this.#variables.get(parent)?.some(v => v.name === name)) return;
    this.#dataSource?.dispose(true);
    const source = this.#dataSource = new CancellationTokenSource();
    const token = source.token;
    try {
      const info = await this.request('dataBreakpointInfo', parent == null
        ? { frameId: this.#frame, name } : { variablesReference: this.#lists.own(parent), name });
      if (!token.isCancellationRequested && (parent != null || this.#watches.get(name) === watch)) return info;
    } catch (error) {
      if (!token.isCancellationRequested) throw error;
    }
  }

  /** For which kinds of access the program can stop at a value. A debugger that names none can only watch changes. */
  async dataAccess(place) {
    const info = await this.dataInfo(place).catch(() => undefined);
    if (!info) return {};
    const kinds = info.accessTypes ?? ['write'];
    const can = kind => !!info.dataId && kinds.includes(kind);
    return { breakWhenValueIsReadSupported: can('read'), breakWhenValueChangesSupported: can('write'),
      breakWhenValueIsAccessedSupported: can('readWrite') };
  }

  async setValue({ context, parent, name, value }) {
    if (!context || context !== this.context || typeof value !== 'string') return;
    const request = parent == null
      ? this.#watches.get(name)?.editable && ['setExpression', { frameId: this.#frame, expression: name }]
      : this.#variableRequest(parent, this.#variables.get(parent)?.find(v => v.name === name));
    if (!request) throw new Error('This debug value cannot be edited.');
    const [command, args] = request;
    await this.request(command, { ...args, value });
    // Assignment may invalidate every variablesReference, including those
    // attached to watch results. Rebuild the scoped tree and evaluate again.
    if (context === this.context) await this.selectFrame(this.#frame, context, { quiet: true });
  }

  // Keep a console even for an adapter with no stack frames, or one
  // supporting evaluation while running. Every transition expires its token,
  // but not when only the values of the same place are read again.
  get consoleContext() {
    if (this.focused() && !this.#stopping && ['paused', 'running'].includes(this.status)) {
      return this.id + ':' + this.#place;
    }
  }

  #publishConsole() {
    this.cancelCompletions();
    if (this.consoleContext) this.publish({ kind: 'console', session: this.id, context: this.consoleContext,
      triggers: consoleTriggers(this.#capabilities) });
  }

  #cancelWork(progressId) {
    if (this.#stopping || this.#capabilities.supportsCancelRequest !== true) return;
    this.request('cancel', { progressId }, 2000).catch(() => {});
  }

  // Hover, inline values and console completions share the DAP cancellation protocol.
  // Settle locally even when the adapter cannot cancel or sends a late reply.
  #cancelRequest(seq) {
    if (!this.#pending.has(seq)) return;
    this.#pending.get(seq)();
    if (!this.#stopping && this.#capabilities.supportsCancelRequest === true) {
      this.request('cancel', { requestId: seq }, 2000).catch(() => {});
    }
  }

  async hover(context, path, token, resolve) {
    // A hover in another file must never evaluate its text against the
    // focused frame, even if both files belong to the same session.
    const frame = this.#frames.find(f => f.id === this.#frame);
    if (!frame?.path || frame.path !== path) return;
    const current = () => context && context === this.context && this.focused() &&
      !this.#resuming.has(this.#threads.stops.get(this.#thread));
    if (!current() || token.isCancellationRequested) return;
    this.#hover?.cancel();
    const source = this.#hover = new CancellationTokenSource(token);
    const valid = () => current() && !source.token.isCancellationRequested;
    let cancellation;
    try {
      const target = await raceTimeout(raceCancellation(resolve(source.token), source.token), 2000, () => source.cancel());
      if (!target || !valid()) return;
      const { expression, range } = target;
      let markdown, value;
      if (this.#capabilities.supportsEvaluateForHovers === true) {
        const args = { frameId: this.#frame, context: 'hover', expression };
        const raw = this.localSource(path);
        // The upstream bridge converts stackTrace paths to URIs but does
        // not convert evaluate arguments back to DAP's native path format.
        if (raw) Object.assign(args, { source: { ...raw, path: this.computer.fileOf(path) ?? path }, line: range.startLineNumber, column: range.startColumn });
        const result = this.request('evaluate', args);
        const seq = this.#seq;
        cancellation = source.token.onCancellationRequested(() => this.#cancelRequest(seq));
        const reply = await raceTimeout(result, 3000, () => source.cancel());
        if (!valid()) return;
        markdown = hoverMarkdown(expression, reply?.result, reply?.type);
        value = reply;
      } else {
        // Never send evaluate without opt-in. Only read the variables of the frame.
        const names = expression.split('.').map(name => name.trim()).filter(Boolean);
        const found = await raceTimeout(this.#findVariable(names, valid), 3000, () => source.cancel());
        if (!valid()) return;
        if (found) markdown = hoverMarkdown(expression, found.value, found.type);
        value = found;
      }
      if (!markdown) return;
      this.#lists.learn([value]);
      return { markdown, range, value: { name: expression, ...describe(value, this.isStyled(false)), changed: undefined } };
    } catch {
      // An unevaluable symbol should fall through to the normal hover.
    } finally {
      if (this.#hover === source) this.#hover = undefined;
      cancellation?.dispose();
      source.dispose();
    }
  }

  /** Follow a path such as `a.b` through the variables. Two different values are no answer. */
  async #findVariable(names, valid) {
    const children = async reference => this.#variables.get(reference) ?? this.#lists.inside(reference);
    const follow = async reference => {
      let found;
      for (const name of names) {
        if (!reference || !valid()) return;
        const same = (await children(reference)).filter(child => child.name === name);
        if (same.length !== 1) return;
        [found] = same;
        reference = found.variablesReference;
      }
      return found;
    };
    const scopes = await this.#scopeLoad ?? [];
    const found = await Promise.all(scopes.filter(scope => !scope.expensive)
      .map(scope => follow(scope.variablesReference).catch(() => undefined)));
    const [first, ...others] = found.filter(Boolean);
    return others.every(other => other.value === first.value) ? first : undefined;
  }

  cancelCompletions(id) {
    const pending = this.#completion;
    if (!pending || (id != null && pending.id !== id)) return;
    this.#completion = undefined;
    this.#cancelRequest(pending.seq);
  }

  async completions({ context, id, text, offset }) {
    if (!context || context !== this.consoleContext || !Number.isSafeInteger(id) ||
        !this.#capabilities.supportsCompletionsRequest) return;
    this.cancelCompletions();
    const args = completionArgs({ text, offset }, this.#frame);
    if (!args) return;
    const response = this.request('completions', args, 5000);
    const ticket = this.#completion = { id, seq: this.#seq };
    const reply = await response.catch(() => undefined);
    if (this.#completion !== ticket || context !== this.consoleContext) return;
    this.#completion = undefined;
    this.publish({ kind: 'consoleItems', context, id, items: consoleItems({ text, offset }, reply?.targets) });
  }

  async evaluate(expression, context) {
    if (!context || context !== this.consoleContext || typeof expression !== 'string' || !expression.trim()) return;
    this.cancelCompletions();
    const frame = this.context ? this.#frame : undefined;
    const done = await this.console.evaluate(expression, this.#frame);
    // The expression can have changed other values.
    if (done && frame != null && this.context && frame === this.#frame) {
      await this.selectFrame(frame, this.context, { quiet: true });
    }
  }

  async threadAction({ id, revision, action }) {
    if (this.#stopping || !this.#threads.accepts(id, revision)) return;
    const paused = this.#threads.stops.has(id);
    if (action === 'thread' && paused && (id !== this.#thread || !this.context)) return this.#showThread(id);
    if (action === 'pauseThread' && !paused) return this.request('pause', { threadId: id });
    if (action === 'terminateThread' && this.endsThreads) return this.request('terminateThreads', { threadIds: [id] });
    if (paused && this.#singleThread) {
      if (action === 'continueThread') return this.#resume('continue', id, true);
      if (action === 'reverseContinueThread') return this.#resume('reverseContinue', id, true, {}, revision);
    }
  }

  /** What the row of a thread has, or the row of a program with one thread. */
  async rowAction({ does, id, revision }) {
    if (this.#stopping || (id == null ? this.#threads.multiple : !this.#threads.accepts(id, revision))) return;
    id ??= this.#threads.first;
    if (id == null) return;
    const paused = this.#threads.stops.has(id);
    if (does === 'pause') return paused ? undefined : this.request('pause', { threadId: id });
    if (!paused) return;
    if (does === 'continue') return this.#resume('continue', id, false);
    if (!['next', 'stepIn', 'stepOut'].includes(does)) return;
    this.#granularities.delete(id);
    return this.#resume(does, id, this.#singleThread && this.#threads.multiple);
  }

  #publishFrameSupport() {
    if (this.context) this.publish({
      kind: 'frameSupport', context: this.context, restart: this.#capabilities.supportsRestartFrame === true,
      targets: this.#capabilities.supportsStepInTargetsRequest === true,
      disassembly: this.#capabilities.supportsDisassembleRequest === true,
      memory: this.#capabilities.supportsReadMemoryRequest === true,
      writes: this.#capabilities.supportsWriteMemoryRequest === true,
      sets: this.#capabilities.supportsSetVariable === true, setsExpressions: this.#capabilities.supportsSetExpression === true,
      jump: this.#capabilities.supportsGotoTargetsRequest === true,
    });
  }

  async restartFrame({ id, context }) {
    if (!context || context !== this.context || this.#capabilities.supportsRestartFrame !== true) return;
    if (!this.#frames.some(frame => frame.id === id && frame.canRestart)) return;
    // restartFrame has no thread arguments. Its acknowledgement retires
    // just this thread's frames until a fresh stop arrives.
    await this.#resume('restartFrame', this.#thread, true, { frameId: id });
  }

  async runToCursor(context, location) {
    const frame = this.#frames.find(item => item.id === this.#frame);
    if (!frame || !this.configured) return;
    this.#pendingTarget?.source.cancel();
    return this.cursor.run(location, frame, () => this.focused() && context === this.context &&
      (!location.uri || cursorLocation(this, location)?.key === location.key),
      () => this.#resume('continue', this.#thread, false));
  }

  async chooseTarget({ context }, request, send, location) {
    const capability = location ? 'supportsGotoTargetsRequest' : 'supportsStepInTargetsRequest';
    if (!context || context !== this.context || this.#capabilities[capability] !== true || this.cursor.installing) return;
    this.#pendingTarget?.source.cancel();
    const source = new CancellationTokenSource();
    this.#pendingTarget = { source, capability, location };
    const token = source.token;
    const current = () => !token.isCancellationRequested && this.focused() && context === this.context;
    let targetId;
    try {
      targetId = await pickDebugTarget(this, token, request, send, location);
      if (!current() || targetId == null) return;
      if (location?.uri && cursorLocation(this, location)?.key !== location.key) return;
    } catch (error) {
      if (current()) throw error;
      return;
    } finally {
      if (this.#pendingTarget?.source === source) this.#pendingTarget = undefined;
      source.dispose();
    }
    if (location) return this.#resume('goto', this.#thread, true, { targetId });
    await this.#resume('stepIn', this.#thread, this.#singleThread && this.#threads.multiple, { targetId });
  }

  async #resume(action, threadId, singleThread, extra = {}, revision) {
    // A later stop on another thread cannot be consumed by this reply.
    // Selecting another frame during the request does not retire a stop.
    const pending = [this.cursor.restoring, this.changing()].filter(Boolean);
    if (pending.length) {
      const epoch = this.#epoch;
      await Promise.all(pending);
      if (epoch !== this.#epoch || this.#stopping) return;
    }
    if (this.cursor.installing || this.#stopping) return;
    if (action === 'stepBack' || action === 'reverseContinue') {
      if (!this.focused() || !this.supportsStepBack || (singleThread && !this.#singleThread)) return;
      if (revision !== undefined && !this.#threads.accepts(threadId, revision)) return;
    }
    // Key in-flight controls by the actual stop, not by the reusable
    // thread ID. A second step can start as soon as a new stop arrives.
    const stop = this.#threads.stops.get(threadId);
    if (!stop || this.#resuming.has(stop)) return;
    const before = new Map(this.#threads.stops);
    this.#resuming.add(stop);
    const moving = threadId === this.#thread || !singleThread;
    if (moving) {
      this.setInlineFrame(undefined);
      this.#hover?.cancel();
      this.#pendingTarget?.source.cancel();
      this.#dataSource?.cancel();
      this.cancelCompletions();
    }
    const args = action === 'restartFrame' ? extra : { threadId, ...extra };
    if (singleThread && action !== 'restartFrame' && action !== 'goto') args.singleThread = true;
    let reply;
    try {
      reply = await this.request(action, args);
    } catch (error) {
      if (this.#stopping || this.#threads.stops.get(threadId) !== stop) return;
      if (moving) this.#showInlineFrame();
      throw error;
    } finally {
      this.#resuming.delete(stop);
    }
    if (this.#stopping || this.#threads.stops.get(threadId) !== stop) return;
    await this.#continued({ threadId, allThreadsContinued: reply?.allThreadsContinued ?? !singleThread }, before);
  }

  continueFromContext(threadId) {
    if (threadId == null) return this.control('continue', {});
    // The upstream call stack menu sends the model ID, not a DAP thread ID.
    for (const id of this.#threads.stops.keys()) {
      if (threadId === 'thread:' + this.id + ':' + id) return this.#resume('continue', id, false);
    }
  }

  async disassemble(event) {
    this.publish(await disassemble(this, event));
  }

  async readMemory(event) {
    this.publish(await readMemory(this, event));
  }

  async writeMemory({ reference, offset, data }) {
    const { context } = this;
    try {
      await this.request('writeMemory', { memoryReference: reference, offset, data });
    } finally {
      // After a failure the window has to forget what it shows already.
      this.publish({ kind: 'memoryChanged', reference, offset, count: Buffer.from(data, 'base64').length });
    }
    // The bytes can belong to a variable.
    if (context && context === this.context) await this.selectFrame(this.#frame, context, { quiet: true });
  }

  async control(action, { threadId: target, revision, granularity }) {
    if (action === 'pause') {
      if (this.#threads.firstRunning == null) await this.#refreshThreads();
      const threadId = this.#threads.firstRunning;
      if (threadId != null) await this.request('pause', { threadId });
    } else if (this.#pauseId && this.#thread != null &&
        ['continue', 'reverseContinue', 'next', 'stepIn', 'stepOut', 'stepBack'].includes(action)) {
      if (target != null && target !== this.#thread) return;
      const step = action !== 'continue' && action !== 'reverseContinue';
      if (step) this.#granularities.set(this.#thread, granularity);
      const extra = step && granularity ? { granularity } : {};
      await this.#resume(action, this.#thread, step && this.#singleThread && this.#threads.multiple, extra, revision);
    }
  }

  /** The debugger starts its program again and keeps this session. */
  async restart(config) {
    this.dto.configuration = config;
    this.#pendingTarget?.source.cancel();
    await this.#continued({ allThreadsContinued: true });
    if (this.#stopping) return;
    await this.request('restart', { arguments: config });
    if (!this.#stopping) void this.#refreshThreads();
  }

  /** Extensions name the thread as the window does in its menus. */
  endThread(threadId) {
    const id = [...this.#threads.ids()].find(id => threadId === 'thread:' + this.id + ':' + id) ?? this.#thread;
    if (this.endsThreads && id != null) return this.request('terminateThreads', { threadIds: [id] });
  }

  /** Whether the program can hear that it should end. */
  get hears() { return this.#launchSent && !this.attached && this.#capabilities.supportsTerminateRequest === true; }

  /**
   * End the program. If it can hear that, it is asked and can clean up. When
   * somebody wants its end once more, it has to end.
   */
  async end(how = {}) {
    if (how.leave || !this.hears || this.#asked || this.#stopping) return this.stop(true, how);
    this.#asked = true;
    await this.request('terminate', { restart: how.restart === true }, NO_LIMIT).catch(error => {
      if (!this.#stopping) throw error;
    });
    if (!how.restart) return;
    await raceTimeout(this.#ended.promise, LAST_WORDS);
    return this.stop(true, { ...how, leave: true });
  }

  /** End the session. What is left of the program goes too, unless it can stay. */
  stop(disconnect = true, options) {
    this.#ended.resolve();
    return this.#stopped ??= this.#shutdown(disconnect, options);
  }

  async #shutdown(disconnect, { leave = false, suspend = false, restart } = {}) {
    // Begin cleanup while setBreakpoints is still allowed. Bound it so a
    // disconnected or hung adapter cannot hold up Stop Debugging.
    const restore = disconnect && (this.cursor.key != null || this.cursor.restoring)
      ? this.cursor.clear().catch(() => {}) : undefined;
    this.#stopping = true;
    this.#settled.resolve();
    this.#pauseId = undefined;
    this.#exception = undefined;
    this.#invalidateFrame();
    if (disconnect) {
      if (restore) await raceTimeout(restore, 500);
      const args = { restart, terminateDebuggee: !this.attached && !leave };
      if (suspend) args.suspendDebuggee = true;
      await this.request('disconnect', args, 2000).catch(() => {});
    }
    for (const finish of this.#pending.values()) finish(new Error('Debug session ended'));
    this.progress.dispose();
    try {
      // Keep extension lifecycle events paired even when adapter disposal fails.
      try {
        await this.api.$stopDASession(this.handle);
      } finally {
        if (this.focused()) {
          await this.api.$acceptStackFrameFocus(undefined);
          if (this.focused()) await this.api.$acceptDebugSessionActiveChanged(undefined);
        }
        // $startDASession caches the DTO even if initialize fails.
        await this.api.$acceptDebugSessionTerminated(this.wire);
      }
    } finally {
      this.ended(this.#launched);
    }
  }
}
