// One thread of a program: the main one of a process, or a worker.
import { OWN } from './breakpoints.mjs';
import { Channel } from './channel.mjs';
import { announcement, BOOTLOADER } from './launch.mjs';
import { Sources } from './sources.mjs';
import { describe } from './values.mjs';
import { isInner } from './web.mjs';

let last = 0;

const OWN_FILE = Sources.key(BOOTLOADER);
const HELPER = 'code-gpui-debug';

// So many steps lead through code that nobody wants to see, before it shows after all.
const HIDDEN_STEPS = 200;

const REASONS = { assert: 'assert', OOM: 'out of memory', XHR: 'XHR or fetch', EventListener: 'event listener', DOM: 'DOM breakpoint' };

export class Target {
  id = ++last;
  scripts = new Map();
  /** Files that stop at their start, with the numbers of those breakpoints. */
  early = new Map();
  /** Where the thread stands, as long as it does. */
  paused;
  /** Where to evaluate something that belongs to no value. */
  context = 1;
  #queue = Promise.resolve(); #step; #entry; #into; #announces; #workers = new Map();

  constructor(debug, channel, about) {
    Object.assign(this, { debug, channel, ...about });
  }

  /** Events count one after another, even if one has to wait for a map. */
  later(run) {
    this.#queue = this.#queue.then(run).catch(error => {
      if (!this.channel.ended) this.debug.output({ category: 'stderr', output: `${error.message}\n` });
    });
  }

  /** Turns the debugger on. The program goes on when this is done. */
  async start() {
    const { channel, debug } = this;
    channel.on('Debugger.scriptParsed', script => this.#parsed(script));
    channel.on('Debugger.breakpointResolved', ({ breakpointId, location }) => debug.breakpoints.resolved(this, breakpointId, location));
    channel.on('Debugger.paused', event => {
      const { place } = this;
      // An old page goes on at once. When its turn comes, the next page can be there.
      if (place === undefined) return void channel.tell('Debugger.resume');
      this.later(() => this.#paused(event, place));
    });
    channel.on('Debugger.resumed', () => this.later(() => this.#resumed()));
    channel.on('Runtime.consoleAPICalled', event => this.later(() => debug.console.write(this, event)));
    channel.on('Runtime.exceptionThrown', ({ exceptionDetails }) => this.later(() => debug.console.thrown(this, exceptionDetails)));
    channel.on('end', () => this.later(() => debug.gone(this)));
    this.listen();
    const hidden = debug.sources.hiddenScripts;
    const enabled = Promise.all([
      channel.call('Runtime.enable'),
      channel.call('Debugger.enable'),
      channel.tell('Debugger.setAsyncCallStackDepth', { maxDepth: debug.config.showAsyncStacks === false ? 0 : 32 }),
      hidden.length ? channel.tell('Debugger.setBlackboxPatterns', { patterns: hidden }) : undefined,
      debug.sources.useMaps && channel.tell('Debugger.setInstrumentationBreakpoint', { instrumentation: 'beforeScriptWithSourceMapExecution' }),
      this.enable(),
    ]);
    if (!this.hurried) await enabled;
    this.started = true;
    const ready = Promise.all([this.pauseOnExceptions(), debug.breakpoints.start(this), this.follow()]);
    if (!this.hurried) await ready;
    if (debug.config.profileStartup && !this.parent) await debug.profileFirst(this);
    await channel.tell('Runtime.runIfWaitingForDebugger');
    await Promise.all([enabled, ready]);
  }

  /** What Node.js tells apart from its debugger. */
  listen() {
    const { channel } = this;
    channel.on('NodeWorker.attachedToWorker', event => this.#worker(event));
    channel.on('NodeWorker.receivedMessageFromWorker', ({ sessionId, message }) => this.#workers.get(sessionId)?.receive(message));
    channel.on('NodeWorker.detachedFromWorker', ({ sessionId }) => this.#workers.get(sessionId)?.end());
    // A program that is done stays until the debugger has left.
    channel.on('NodeRuntime.waitingForDisconnect', () => this.later(() => this.depart()));
    channel.on('Runtime.executionContextDestroyed', ({ executionContextId }) => {
      if (executionContextId === 1) this.later(() => this.depart());
    });
    channel.on('end', () => { for (const worker of this.#workers.values()) worker.end(); });
  }

  /** The program has run, and only its profile is left to be written. */
  async depart() {
    await this.profile?.stop().catch(() => {});
    this.channel.close?.();
  }

  enable() {
    // A worker would wait for the debugger, and its program for the worker.
    if (!this.parent) return this.channel.tell('NodeRuntime.notifyWhenWaitingForDisconnect', { enabled: true });
  }

  /** The breakpoints of the debugger itself, and the workers. */
  async follow() {
    await Promise.all([this.#stopAtEntry(), this.#listenForFiles()]);
    if (this.debug.config.autoAttachChildProcesses !== false) await this.channel.tell('NodeWorker.enable', { waitForDebuggerOnStart: true });
  }

  async #stopAtEntry() {
    if (!this.entry) return;
    const { breakpointId } = await this.channel.call('Debugger.setBreakpointByUrl', { lineNumber: 0, columnNumber: 0,
      urlRegex: this.debug.sources.addresses(this.entry) }).catch(() => ({}));
    this.#entry = breakpointId;
  }

  async #listenForFiles() {
    if (!this.debug.sources.useMaps) return;
    const { breakpointId } = await this.channel.tell('Debugger.setBreakpointByUrl', { lineNumber: announcement(), urlRegex: this.debug.sources.addresses(BOOTLOADER) }) ?? {};
    this.#announces = breakpointId;
  }

  pauseOnExceptions() {
    const { caught, uncaught } = this.debug.exceptions;
    const state = caught && uncaught ? 'all' : caught ? 'caught' : uncaught ? 'uncaught' : 'none';
    // Old programs can't tell the two apart.
    return this.channel.call('Debugger.setPauseOnExceptions', { state })
      .catch(() => this.channel.tell('Debugger.setPauseOnExceptions', { state: 'all' }));
  }

  #worker({ sessionId, workerInfo }) {
    const { channel } = this;
    const worker = new Channel(message => channel.tell('NodeWorker.sendMessageToWorker', { sessionId, message }));
    // The bootloader has one to talk to the debugger.
    if (workerInfo.title?.includes(HELPER)) return void worker.tell('Runtime.runIfWaitingForDebugger');
    // A worker that is done waits until the debugger has left, too.
    worker.close = () => channel.tell('NodeWorker.detach', { sessionId }).then(() => worker.end());
    this.#workers.set(sessionId, worker);
    worker.on('end', () => this.#workers.delete(sessionId));
    void this.debug.join(worker, { pid: this.pid, parent: this, script: workerInfo.url, title: workerInfo.title });
  }

  #parsed({ scriptId, url, sourceMapURL, isModule, startLine, startColumn, executionContextId, executionContextAuxData, resolvedBreakpoints = [] }) {
    if (url.startsWith(OWN)) return;
    const { sources, breakpoints } = this.debug;
    const script = { target: this, id: scriptId, url, isModule, path: sources.pathOf(url), mapUrl: sourceMapURL,
      inside: this.page && Boolean(startLine || startColumn), frameId: executionContextAuxData?.frameId, contextId: executionContextId };
    script.own = script.path && Sources.key(script.path) === OWN_FILE;
    this.scripts.set(scriptId, script);
    const mapped = script.mapped = sources.load(script);
    script.ready = (async () => {
      const map = await mapped;
      if (map?.problem) return this.debug.output({ category: 'stderr', output: map.problem + '\n' });
      script.map = map;
      if (map) await breakpoints.loaded(this, script);
    })();
    script.mapped = mapped.then(map => { if (map?.sources) script.map = map; });
    for (const { breakpointId, location } of resolvedBreakpoints) breakpoints.resolved(this, breakpointId, location);
    if (url && !script.own && !(this.page && isInner(url))) void script.ready.then(() => this.debug.loaded(script));
  }

  async textOf(scriptId) {
    return (await this.channel.call('Debugger.getScriptSource', { scriptId })).scriptSource;
  }

  /** Where a place of the program comes from: `{ source, line, column, script }`. `made` is code that no file has. */
  async locate({ scriptId, lineNumber: line, columnNumber: column = 0 }) {
    const script = this.scripts.get(scriptId);
    if (!script) return;
    await script.mapped;
    const { sources } = this.debug, from = script.map?.original(line, column);
    if (from) return { source: sources.ofMap(script.map, from.source), line: from.line, column: from.column, script };
    return { source: sources.ofScript(script), line, column, script, made: Boolean(script.map) };
  }

  /** The document that runs, or nothing while the debugger loads another one. */
  get place() { return 0; }

  async #paused({ callFrames, reason, data, hitBreakpoints = [], asyncStackTrace }, place) {
    const { channel, debug } = this, step = this.#step;
    // A stop of a page that has gone must not let the next one run.
    const isOver = () => this.place !== place;
    const goOn = () => isOver() && this.place !== undefined ? undefined : channel.tell('Debugger.resume');
    if (isOver()) return goOn();
    const reasons = reason === 'ambiguous' ? data.reasons : [{ reason, auxData: data }];
    const loading = reasons.find(({ reason }) => reason === 'instrumentation');
    if (loading) {
      // A script with a map is about to run. Its breakpoints come first.
      await this.scripts.get(loading.auxData.scriptId)?.ready;
      if (reasons.length === 1) return goOn();
    }
    if (this.#announces !== undefined && hitBreakpoints.includes(this.#announces)) {
      const { result } = await channel.call('Debugger.evaluateOnCallFrame', { callFrameId: callFrames[0].callFrameId, expression: '[file, map]', returnByValue: true });
      await debug.breakpoints.announced(this, ...result.value);
      return goOn();
    }
    const isOwn = ({ location }) => this.scripts.get(location.scriptId)?.own;
    callFrames = callFrames.filter((frame, i) => !i || !isOwn(frame));
    const early = [...this.early.values()].some(id => hitBreakpoints.includes(id));
    if (early) await this.scripts.get(callFrames[0].location.scriptId)?.ready;
    const top = await this.locate(callFrames[0].location);
    const entry = this.#entry !== undefined && hitBreakpoints.includes(this.#entry);
    const hits = early ? debug.breakpoints.at(this, callFrames[0].location) : debug.breakpoints.hit(this, hitBreakpoints), counted = [];
    for (const point of hits) {
      point.visits++;
      if (point.hits && !point.hits(point.visits)) continue;
      if (point.log && point.hits) await channel.tell('Debugger.evaluateOnCallFrame', { callFrameId: callFrames[0].callFrameId, expression: point.logCode });
      if (!point.log) counted.push(point);
    }
    const into = this.#into !== undefined && hitBreakpoints.includes(this.#into);
    if (this.#into !== undefined) {
      await channel.tell('Debugger.removeBreakpoint', { breakpointId: this.#into });
      this.#into = undefined;
      if (into && !counted.length) {
        this.#step = { method: 'stepInto', count: 0, depth: callFrames.length };
        return channel.tell('Debugger.stepInto');
      }
    }
    const kind = reasons.find(({ reason }) => reason === 'exception' || reason === 'promiseRejection');
    const thrown = kind && await this.#counts(kind.auxData) ? kind : undefined;
    // An exception that doesn't count leaves nothing to stop for, and neither
    // does a breakpoint that is not due. A step can end at such a place.
    const other = !kind && ((!hits.length && !early) || (step && callFrames.length <= step.depth));
    const start = reason === 'Break on start';
    if (start) await this.settle?.();
    if ((!entry && !counted.length && !thrown && !other) || (start && !this.entry && (this.parent || debug.config.continueOnAttach))) return goOn();
    if (isOver()) return goOn();
    if (step && !entry && !counted.length && !thrown && step.count < HIDDEN_STEPS
      && top && (isOwn(callFrames[0]) || (top.made && debug.config.smartStep !== false) || debug.sources.isSkipped(top.source))) {
      step.count++;
      return channel.tell('Debugger.' + step.method);
    }
    if (entry) {
      await channel.tell('Debugger.removeBreakpoint', { breakpointId: this.#entry });
      this.#entry = undefined;
    }
    const text = thrown && await debug.console.mapped(this, describe(thrown.auxData, { raw: true }));
    if (isOver()) return goOn();
    this.#step = undefined;
    this.paused = { callFrames, asyncStackTrace, thrown: thrown?.auxData };
    const body = entry || start ? { reason: 'entry', description: 'Paused on entry' }
      : thrown ? { reason: 'exception', description: thrown.reason === 'exception' ? 'Paused on exception' : 'Paused on promise rejection', text }
      : counted.length ? { reason: 'breakpoint', description: 'Paused on breakpoint', hitBreakpointIds: counted.map(({ id }) => id) }
      : step ? { reason: step.again ? 'restart' : 'step', description: 'Paused' }
      : reason === 'debugCommand' || this.asked ? { reason: 'pause', description: 'Paused' }
      : { reason: 'pause', description: 'Paused on ' + (REASONS[reason] ?? 'debugger statement') };
    this.asked = false;
    debug.stopped(this, body);
    if (this.profile?.endsAt(counted)) void this.profile.stop().catch(() => {});
  }

  /** Whether an exception fits the condition that the user has for it. */
  async #counts(thrown) {
    const { exceptions } = this.debug;
    const condition = (thrown?.uncaught && exceptions.uncaught?.condition) || exceptions.caught?.condition || exceptions.uncaught?.condition;
    if (!condition) return true;
    const { result } = await this.channel.call('Runtime.callFunctionOn', {
      functionDeclaration: `function (error) { try { return Boolean(${condition}\n) } catch { return false } }`,
      executionContextId: thrown.objectId ? undefined : this.context, objectId: thrown.objectId, returnByValue: true,
      arguments: [thrown.objectId ? { objectId: thrown.objectId } : { value: thrown.value }] });
    return result.value === true;
  }

  #resumed() {
    if (!this.paused) return;
    this.#leave();
    this.debug.event('continued', { threadId: this.id, allThreadsContinued: false });
  }

  #leave() {
    this.paused = undefined;
    this.debug.left(this);
    void this.channel.tell('Runtime.releaseObjectGroup', { objectGroup: 'paused' });
  }

  /** Go on: `resume`, `stepOver`, `stepInto` or `stepOut`. */
  async go(method, params) {
    if (!this.paused) throw new Error('The thread is not paused.');
    this.#step = method.startsWith('step') ? { method, count: 0, depth: this.paused.callFrames.length } : undefined;
    this.#leave();
    await this.channel.call('Debugger.' + method, params);
  }

  /** Step into one of the calls in a line. */
  async goInto(location) {
    const { channel } = this;
    if (!this.paused) throw new Error('The thread is not paused.');
    const { scriptId, lineNumber, columnNumber } = this.paused.callFrames[0].location;
    if (scriptId === location.scriptId && lineNumber === location.lineNumber && columnNumber === location.columnNumber) return this.go('stepInto');
    this.#into = (await channel.call('Debugger.setBreakpoint', { location })).breakpointId;
    await this.go('resume');
  }

  /** Run a function again from its start. */
  async again(callFrameId) {
    if (!this.paused) throw new Error('The thread is not paused.');
    this.#step = { method: 'stepInto', count: 0, depth: Infinity, again: true };
    const { paused } = this;
    this.#leave();
    try {
      await this.channel.call('Debugger.restartFrame', { callFrameId, mode: 'StepInto' });
    } catch (error) {
      this.#step = undefined;
      this.paused = paused;
      throw error;
    }
  }

  async pause() {
    this.asked = true;
    await this.channel.call('Debugger.pause');
    // V8 forgets it when the program was just in code that is skipped.
    const again = setInterval(() => {
      if (this.asked && !this.paused && !this.channel.ended) void this.channel.tell('Debugger.pause');
      else clearInterval(again);
    }, 100);
  }

  /** The functions that the thread is in, and those that led to them before a wait. */
  frames() {
    if (!this.paused) throw new Error('The thread is not paused.');
    return this.paused.rows ??= (async () => {
      const { callFrames, asyncStackTrace } = this.paused;
      const rows = await Promise.all(callFrames.map(async call => ({ call, name: nameOf(call), at: await this.locate(call.functionLocation && !call.location ? call.functionLocation : call.location) })));
      for (let stack = asyncStackTrace; stack; stack = stack.parent) {
        const frames = await Promise.all(stack.callFrames.filter(({ scriptId }) => !this.scripts.get(scriptId)?.own).map(async frame => ({ name: frame.functionName || '<anonymous>', at: await this.locate(frame) })));
        if (frames.length) rows.push({ label: stack.description || 'async' }, ...frames);
      }
      return rows.map(row => ({ ...row, target: this }));
    })();
  }
}

function nameOf({ functionName, this: owner }) {
  if (!functionName) return '<anonymous>';
  const kind = owner?.type === 'object' && owner.className;
  return kind && !['Object', 'global', 'Window', 'Module'].includes(kind) && !functionName.includes('.') ? `${kind}.${functionName}` : functionName;
}
