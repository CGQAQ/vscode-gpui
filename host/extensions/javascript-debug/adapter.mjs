// A debugger for programs that run in Node.js, and for pages in a browser. It
// speaks the Debug Adapter Protocol to the editor and the protocol of the
// inspector to the program.
import { setTimeout as wait } from 'node:timers/promises';
import { Breakpoints } from './breakpoints.mjs';
import { kindOfBrowser } from './browser.mjs';
import { connect } from './channel.mjs';
import { completions } from './completions.mjs';
import { Console } from './console.mjs';
import { Pages } from './pages.mjs';
import { Profile } from './profile.mjs';
import { Program } from './program.mjs';
import { Sources } from './sources.mjs';
import { Target } from './target.mjs';
import { argument, copyText, describe, functions, kindOf, lengthOf, member, parts } from './values.mjs';

const SCOPES = { local: 'Local', closure: 'Closure', block: 'Block', catch: 'Catch Block', with: 'With Block', script: 'Script', module: 'Module', eval: 'Eval', global: 'Global' };

export const CAPABILITIES = {
  supportsConfigurationDoneRequest: true, supportsConditionalBreakpoints: true, supportsHitConditionalBreakpoints: true,
  supportsLogPoints: true, supportsEvaluateForHovers: true, supportsSetVariable: true, supportsSetExpression: true,
  supportsRestartFrame: true, supportsStepInTargetsRequest: true, supportsCompletionsRequest: true, completionTriggerCharacters: ['.', '[', '"', "'"],
  supportsExceptionInfoRequest: true, supportsExceptionFilterOptions: true, supportsLoadedSourcesRequest: true,
  supportsBreakpointLocationsRequest: true, supportsTerminateRequest: true, supportTerminateDebuggee: true,
  supportsRestartRequest: true, supportsDelayedStackTraceLoading: true, supportsClipboardContext: true,
  supportsValueFormattingOptions: true, supportsANSIStyling: true,
  exceptionBreakpointFilters: [
    { filter: 'all', label: 'Caught Exceptions', default: false, supportsCondition: true, conditionDescription: 'error.name == "MyError"', description: "Breaks on all throw errors, even if they're caught later." },
    { filter: 'uncaught', label: 'Uncaught Exceptions', default: false, supportsCondition: true, conditionDescription: 'error.name == "MyError"', description: 'Breaks only on errors or promise rejections that are not handled.' },
  ],
};

/** The same value with a preview, which those of a frame don't have. */
async function whole({ channel }, remote) {
  if (!remote.objectId || remote.preview || remote.type === 'function') return remote;
  const { result } = await channel.tell('Runtime.callFunctionOn', { objectId: remote.objectId, functionDeclaration: 'function () { return this }', generatePreview: true, objectGroup: 'paused' }) ?? {};
  return result ?? remote;
}

export class Debug {
  exceptions = {};
  targets = new Set();
  #emit; #last = 0; #frames = new Map(); #refs = new Map(); #lastRef = 0; #configured; #known = new Set(); #ended = false;

  /**
   * `emit` gets the messages for the editor. `host` is what only the
   * extension can do: `terminal` and `take`.
   */
  constructor(emit, host = {}) {
    this.#emit = emit;
    this.host = host;
    this.configured = new Promise(done => { this.#configured = done; });
  }

  #send(message) { this.#emit({ seq: ++this.#last, ...message }); }

  event(event, body) { if (!this.#ended || event === 'exited' || event === 'terminated') this.#send({ type: 'event', event, body }); }

  output(body) { this.event('output', body); }

  /** Asks the editor for something, such as a terminal. */
  ask(command, args) {
    return new Promise((resolve, reject) => {
      const seq = this.#last + 1;
      (this.asked ??= new Map()).set(seq, { resolve, reject });
      this.#send({ type: 'request', command, arguments: args });
    });
  }

  async receive(message) {
    if (message.type === 'response') {
      const asked = this.asked?.get(message.request_seq);
      this.asked?.delete(message.request_seq);
      if (message.success) asked?.resolve(message.body ?? {});
      else asked?.reject(new Error(message.message ?? message.body?.error?.format ?? 'The editor could not do this.'));
      return;
    }
    const { seq, command, arguments: args = {} } = message;
    const answer = { type: 'response', request_seq: seq, command };
    try {
      const run = Object.hasOwn(requests, command) && requests[command];
      if (!run) throw new Error(`The debugger doesn't know ${command}.`);
      const body = await run.call(this, args);
      this.#send({ ...answer, success: true, body });
    } catch (error) {
      this.#send({ ...answer, success: false, message: error.message, body: { error: { id: 1, format: error.message, showUser: !error.quiet } } });
    }
  }

  /** Takes the configuration, and waits until the editor has sent all breakpoints. */
  async begin(config, start) {
    this.config = config;
    const pages = Boolean(kindOfBrowser(config.type));
    this.sources = new Sources(config, config.__workspace ?? config.cwd, { pages });
    this.console = new Console(this);
    this.breakpoints = new Breakpoints(this.sources, () => [...this.targets].filter(target => target.started), breakpoint => this.event('breakpoint', { reason: 'changed', breakpoint }));
    // Whether a mistake in a condition is a reason to stop.
    this.breakpoints.stops = config.breakOnConditionalError;
    this.program = pages ? new Pages(this) : new Program(this);
    this.event('initialized');
    await this.configured;
    try {
      await start.call(this.program);
    } catch (error) {
      queueMicrotask(() => this.finish());
      throw error;
    }
  }

  /** A new thread. `about` has what is known of its program. */
  async join(channel, about, Kind = Target) {
    const target = new Kind(this, channel, about);
    const name = about.script?.replace(/^file:\/+/, '').split(/[\\/]/).pop();
    target.name ??= about.parent ? about.title && name ? `${about.title} ${name}` : about.title || name || 'Worker'
      : `${name || (about.port ? 'Remote Process' : 'node')}${about.pid ? ` [${about.pid}]` : about.port ? ` [${about.port}]` : ''}`;
    this.targets.add(target);
    this.event('thread', { reason: 'started', threadId: target.id });
    try {
      await target.start();
    } catch (error) {
      if (!channel.ended) this.output({ category: 'stderr', output: error.message + '\n' });
    }
    return target;
  }

  /** Connects to a program that has said its address. */
  async meet(about) {
    const channel = await connect(about.url);
    return this.join(channel, about);
  }

  /** A thread has ended. */
  gone(target) {
    if (!this.targets.delete(target)) return;
    this.breakpoints.drop(target);
    this.left(target);
    this.event('thread', { reason: 'exited', threadId: target.id });
    for (const script of target.scripts.values()) this.unload(script);
    if (!target.parent) void this.program.gone();
  }

  finish(restart) {
    if (this.#ended) return;
    this.#ended = true;
    this.program?.dispose();
    for (const target of this.targets) target.channel.close?.();
    this.event('terminated', restart ? { restart } : {});
    this.host.ended?.();
  }

  stopped(target, body) {
    this.event('stopped', { threadId: target.id, allThreadsStopped: false, ...body });
  }

  /** What belongs to the place where a thread stood is not there any more. */
  left(target) {
    for (const [id, frame] of this.#frames) if (frame.target === target) this.#frames.delete(id);
    for (const [id, ref] of this.#refs) if (ref.target === target && !ref.stays) this.#refs.delete(id);
  }

  loaded(script) {
    const { sources } = this;
    const all = script.map ? script.map.sources.map((_, i) => sources.ofMap(script.map, i)) : [sources.ofScript(script)];
    for (const source of all) {
      if (this.#known.has(source)) continue;
      this.#known.add(source);
      this.event('loadedSource', { reason: 'new', source: sources.describe(source) });
    }
  }

  unload(script) {
    // Files stay in the list, and texts without a file go with their thread.
    const source = script.path ? undefined : this.sources.ofScript(script);
    if (source && !source.inner && this.#known.delete(source)) this.event('loadedSource', { reason: 'removed', source: this.sources.describe(source) });
  }

  #target(id) {
    for (const target of this.targets) if (target.id === id) return target;
    throw new Error('This thread has ended.');
  }

  #frame(id) {
    const frame = this.#frames.get(id);
    if (!frame) throw new Error('The program went on.');
    return frame;
  }

  #ref(ref) {
    const id = ++this.#lastRef;
    this.#refs.set(id, ref);
    return id;
  }

  /** What a console wrote, as one thing that can be opened. */
  logged(target, args) {
    return this.#ref({ target, stays: true, rows: args });
  }

  /** A value for the editor. */
  #value(target, remote, { path, format, raw, stays } = {}) {
    const count = lengthOf(remote);
    return {
      value: describe(remote, { hex: format?.hex, raw }), type: kindOf(remote), evaluateName: path,
      variablesReference: remote.objectId && remote.type !== 'symbol' ? this.#ref({ target, stays, objectId: remote.objectId, path }) : 0,
      ...count && { indexedVariables: count, namedVariables: 1 },
    };
  }

  async stack({ threadId, startFrame = 0, levels = 0 }) {
    const target = this.#target(threadId), rows = await target.frames();
    const wanted = rows.slice(startFrame, levels ? startFrame + levels : undefined);
    const stackFrames = wanted.map(row => {
      if (row.label) return { id: this.#keep(row), name: row.label, line: 0, column: 0, presentationHint: 'label' };
      const { at, name } = row, source = at && this.sources.describe(at.source);
      return { id: this.#keep(row), name, source, line: (at?.line ?? -1) + 1, column: (at?.column ?? -1) + 1, canRestart: Boolean(row.call?.canBeRestarted ?? row.call),
        ...source?.presentationHint && { presentationHint: 'subtle' } };
    });
    return { stackFrames, totalFrames: rows.length };
  }

  #keep(row) {
    row.id ??= ++this.#lastRef;
    this.#frames.set(row.id, row);
    return row.id;
  }

  async scopes({ frameId }) {
    const frame = this.#frame(frameId), { call, target } = frame;
    if (!call) return { scopes: [] };
    const scopes = await Promise.all(call.scopeChain.map(async ({ type, name, object, startLocation, endLocation }, number) => {
      const [from, to] = await Promise.all([startLocation, endLocation].map(place => place && target.locate(place)));
      const known = SCOPES[type] ?? type;
      return {
        name: type === 'closure' && name ? `Closure (${name})` : known, expensive: type === 'global',
        ...type === 'local' && { presentationHint: 'locals' },
        variablesReference: this.#ref({ target, objectId: object.objectId, path: '', scope: { frame, number, type } }),
        ...from && to && from.source === to.source && !from.made && { source: this.sources.describe(from.source), line: from.line + 1, column: from.column + 1, endLine: to.line + 1, endColumn: to.column + 1 },
      };
    }));
    return { scopes };
  }

  async variables({ variablesReference, filter, start, count, format }) {
    const ref = this.#refs.get(variablesReference);
    if (!ref) throw new Error('The program went on.');
    const { target, path, scope, stays } = ref;
    if (ref.rows) {
      return { variables: ref.rows.map((remote, i) => ({ name: ref.rows.length === 1 ? '' : String(i), ...this.#value(target, remote, { format, stays }) })) };
    }
    if (ref.getter) return { variables: [{ name: '', ...await this.#read(ref, format), presentationHint: { lazy: false } }] };
    const rows = await parts(target.channel, ref.objectId, { filter, start, count });
    const variables = rows.map(row => {
      const evaluateName = member(path, row.name);
      const presentationHint = { ...row.hidden || row.inside ? { visibility: 'internal' } : row.name.startsWith('#') ? { visibility: 'private' } : {}, ...!row.writable && { attributes: ['readOnly'] } };
      if (row.other) return { name: row.name, value: row.other, variablesReference: 0, presentationHint };
      if (!row.get) return { name: row.name, ...this.#value(target, row.value, { path: evaluateName, format, stays }), presentationHint };
      return { name: row.name, value: '(...)', evaluateName, presentationHint: { ...presentationHint, lazy: true },
        variablesReference: this.#ref({ target, stays, objectId: ref.objectId, getter: row, path: evaluateName }) };
    });
    if (scope && scope.number === 0) {
      const { call } = scope.frame;
      if (call.returnValue) variables.unshift({ name: 'Return value', ...this.#value(target, await whole(target, call.returnValue), { format }), presentationHint: { attributes: ['readOnly'] } });
    }
    if (scope?.type === 'local' || (scope?.number === 0 && !scope.frame.call.scopeChain.some(({ type }) => type === 'local'))) {
      variables.push({ name: 'this', ...this.#value(target, await whole(target, scope.frame.call.this), { path: 'this', format }) });
    }
    return { variables };
  }

  /** Runs a getter. */
  async #read({ target, objectId, getter, path, stays }, format) {
    const { result, exceptionDetails } = await target.channel.call('Runtime.callFunctionOn', { objectId, generatePreview: true, silent: true,
      functionDeclaration: getter.symbol ? functions.readSymbol : functions.read, arguments: [getter.symbol ? argument(getter.symbol) : { value: getter.name }], objectGroup: 'paused' });
    const remote = exceptionDetails ? exceptionDetails.exception : result;
    return this.#value(target, remote, { path, format, stays });
  }

  /** Evaluates a text where a frame stands, or in the program as a whole. */
  async run(frameId, expression, options = {}) {
    const frame = frameId === undefined ? undefined : this.#frame(frameId);
    const target = frame?.target ?? [...this.targets].find(({ paused }) => paused) ?? [...this.targets][0];
    if (!target) throw new Error('No program is running.');
    const all = { expression, generatePreview: true, silent: true, includeCommandLineAPI: true, objectGroup: options.stays ? 'console' : 'paused', ...options.returnByValue && { returnByValue: true, generatePreview: false }, ...options.pure && { throwOnSideEffect: true, timeout: 500 } };
    const { result, exceptionDetails } = frame?.call
      ? await target.channel.call('Debugger.evaluateOnCallFrame', { ...all, callFrameId: frame.call.callFrameId })
      : await target.channel.call('Runtime.evaluate', { ...all, ...options.repl && { replMode: true, awaitPromise: true } });
    return { result, exceptionDetails, target, frame };
  }

  async evaluate({ expression, frameId, context, format }) {
    const repl = context === 'repl';
    // An object looks like a block of code at the start of a line.
    const text = /^\s*\{[\s\S]*\}\s*;?\s*$/.test(expression) ? `(${expression.replace(/;\s*$/, '')}\n)` : expression;
    let answer = await this.run(frameId, text, { repl, stays: repl, pure: context === 'hover' });
    if (text !== expression && answer.exceptionDetails?.exception?.className === 'SyntaxError') answer = await this.run(frameId, expression, { repl, stays: repl, pure: context === 'hover' });
    const { result, exceptionDetails, target } = answer;
    if (exceptionDetails) throw this.#failure(exceptionDetails, repl ? 'Uncaught ' : '', !repl);
    if (context === 'clipboard') {
      if (!result.objectId) return { result: describe(result, { raw: true }), variablesReference: 0 };
      const copied = await target.channel.call('Runtime.callFunctionOn', { objectId: result.objectId, functionDeclaration: copyText, returnByValue: true, silent: true });
      return { result: String(copied.result.value ?? describe(result)), variablesReference: 0 };
    }
    const { value, ...rest } = this.#value(target, result, { path: expression, format, stays: repl });
    return { result: value, ...rest };
  }

  #failure({ exception, text }, before, short) {
    const said = exception ? describe(exception, { raw: true }) : text;
    // The places in it are those of what somebody has typed.
    const error = new Error(before + (short || exception?.subtype === 'error' ? said.split('\n    at ')[0] : said));
    error.quiet = true;
    return error;
  }

  async setVariable({ variablesReference, name, value, format }) {
    const ref = this.#refs.get(variablesReference);
    if (!ref) throw new Error('The program went on.');
    const { target, scope, objectId, path } = ref;
    const frameId = scope?.frame.id ?? [...this.#frames.values()].find(frame => frame.target === target)?.id;
    const { result, exceptionDetails } = await this.run(frameId, `(${value}\n)`);
    if (exceptionDetails) throw this.#failure(exceptionDetails, '', true);
    if (scope && scope.type !== 'global') {
      if (name === 'this' || name === 'Return value') throw new Error(`${name} can't be changed.`);
      await target.channel.call('Debugger.setVariableValue', { scopeNumber: scope.number, variableName: name, newValue: argument(result), callFrameId: scope.frame.call.callFrameId });
    } else {
      const set = await target.channel.call('Runtime.callFunctionOn', { objectId, functionDeclaration: functions.write, silent: true, arguments: [{ value: name }, argument(result)] });
      if (set.exceptionDetails) throw this.#failure(set.exceptionDetails, '', true);
    }
    return this.#value(target, result, { path: member(path, name), format });
  }

  async setExpression({ expression, value, frameId, format }) {
    const { result, exceptionDetails, target } = await this.run(frameId, `${expression} = (${value}\n)`);
    if (exceptionDetails) throw this.#failure(exceptionDetails, '', true);
    return this.#value(target, result, { path: expression, format });
  }

  async exceptionInfo({ threadId }) {
    const { paused } = this.#target(threadId), thrown = paused?.thrown;
    if (!thrown) throw new Error('The thread is not paused on an exception.');
    const text = await this.console.mapped(this.#target(threadId), describe(thrown, { raw: true }));
    return { exceptionId: thrown.className ?? kindOf(thrown), description: thrown.subtype === 'error' ? text.split('\n    at ')[0] : text,
      breakMode: thrown.uncaught ? 'unhandled' : 'always', details: { stackTrace: text, evaluateName: undefined } };
  }

  /** The places of a file where a breakpoint can be. */
  async places({ source: asked, line, column = 1, endLine = line, endColumn }) {
    const source = this.sources.find(asked), found = new Map();
    if (!source) return { breakpoints: [] };
    const key = source.key ?? this.sources.byRef(asked.sourceReference)?.key;
    for (const target of this.targets) {
      for (const script of target.scripts.values()) {
        await script.ready;
        const index = script.map ? script.map.sources.findIndex((_, i) => this.sources.ofMap(script.map, i).key === key) : -1;
        const own = !script.map && this.sources.ofScript(script);
        if (index < 0 && (!own || (key ? own.key !== key : own.ref !== asked.sourceReference))) continue;
        const lines = index < 0 ? Array.from({ length: endLine - line + 1 }, (_, i) => line - 1 + i)
          : [...new Set(script.map.rows.filter(row => row[2] === index && row[3] >= line - 1 && row[3] <= endLine - 1).map(row => row[0]))];
        for (const row of lines) {
          const { locations } = await target.channel.call('Debugger.getPossibleBreakpoints', { start: { scriptId: script.id, lineNumber: row, columnNumber: 0 }, end: { scriptId: script.id, lineNumber: row + 1, columnNumber: 0 } })
            .catch(() => ({ locations: [] }));
          for (const { lineNumber, columnNumber = 0 } of locations) {
            const at = index < 0 ? { line: lineNumber, column: columnNumber } : script.map.original(lineNumber, columnNumber);
            if (!at || (index >= 0 && at.source !== index) || at.line < line - 1 || at.line > endLine - 1) continue;
            if ((at.line === line - 1 && at.column < column - 1) || (endColumn && at.line === endLine - 1 && at.column >= endColumn)) continue;
            found.set(at.line + ':' + at.column, { line: at.line + 1, column: at.column + 1 });
          }
        }
        if (found.size) break;
      }
      if (found.size) break;
    }
    return { breakpoints: [...found.values()].sort((a, b) => a.line - b.line || a.column - b.column) };
  }

  /** The calls in the rest of a line. */
  async calls({ frameId }) {
    const { call, target } = this.#frame(frameId);
    if (!call) return { targets: [] };
    const { scriptId, lineNumber, columnNumber = 0 } = call.location;
    const { locations } = await target.channel.call('Debugger.getPossibleBreakpoints', { restrictToFunction: true, start: call.location, end: { scriptId, lineNumber: lineNumber + 1, columnNumber: 0 } });
    const lines = (await target.textOf(scriptId)).split('\n');
    this.intoCalls = locations.filter(place => place.type === 'call');
    const targets = [];
    for (const [id, place] of this.intoCalls.entries()) {
      const at = await target.locate(place), rest = lines[place.lineNumber].slice(place.columnNumber ?? 0);
      const name = /^(?:new\s+)?[\p{L}\p{N}_$.#?]*/u.exec(rest)[0] || lines[lineNumber].slice(columnNumber, place.columnNumber).trim();
      targets.push({ id, label: name + '(…)', line: at.line + 1, column: at.column + 1 });
    }
    return { targets };
  }

  /** The profile of a thread, or of the first one. */
  async profile(threadId, options) {
    const target = threadId === undefined ? [...this.targets][0] : this.#target(threadId);
    if (!target) throw new Error('No program is running.');
    if (target.profile) throw new Error('A profile of this thread is running already.');
    const profile = target.profile = new Profile(target, options);
    try {
      await profile.start();
    } catch (error) {
      target.profile = undefined;
      throw error;
    }
    if (target.paused && target.profile) await target.go('resume');
    return profile.file;
  }

  /** The program has asked for a profile from its start. */
  async profileFirst(target) {
    if (this.profiled) return;
    this.profiled = true;
    await this.profile(target.id, { kind: 'cpu' }).catch(error => this.output({ category: 'stderr', output: error.message + '\n' }));
  }

  /** Writes what there is before a program ends. */
  async saveProfiles() {
    const all = [...this.targets].flatMap(({ profile }) => profile ? [profile.stop().catch(() => {})] : []);
    if (all.length) await Promise.race([Promise.all(all), wait(5000, undefined, { ref: false })]);
  }

  async toggleSkip(source) {
    this.sources.toggle(source);
    const patterns = this.sources.hiddenScripts;
    await Promise.all([...this.targets].map(target => target.channel.tell('Debugger.setBlackboxPatterns', { patterns })));
    // The editor asks again for the frames.
    for (const target of this.targets) if (target.paused) this.stopped(target, { reason: 'pause', description: 'Paused' });
  }

  /** Leaves the programs alone, and lets them go on. */
  async detach() {
    await Promise.all([...this.targets].map(async ({ channel }) => {
      await channel.tell('Debugger.disable');
      await channel.tell('Runtime.runIfWaitingForDebugger');
      channel.close?.();
    }));
  }

  configure() { this.#configured(); }
  target(id) { return this.#target(id); }
  frame(id) { return this.#frame(id); }
}

const requests = {
  initialize() { return CAPABILITIES; },
  launch(config) { return this.begin(config, this.host.terminal && config.type === 'node-terminal' ? function () { return this.terminal(); } : function () { return this.launch(); }); },
  attach(config) { return this.begin(config, function () { return this.attach(); }); },
  configurationDone() { this.configure(); return {}; },
  async setBreakpoints({ source, breakpoints, lines }) {
    return { breakpoints: await this.breakpoints.set(source, breakpoints ?? (lines ?? []).map(line => ({ line }))) };
  },
  async setExceptionBreakpoints({ filters = [], filterOptions = [] }) {
    const rows = [...filters.map(filterId => ({ filterId })), ...filterOptions];
    const find = id => { const row = rows.find(row => row.filterId === id); return row && { condition: row.condition?.trim() }; };
    this.exceptions = { caught: find('all'), uncaught: find('uncaught') };
    await Promise.all([...this.targets].filter(target => target.started).map(target => target.pauseOnExceptions()));
    return {};
  },
  async threads() {
    await Promise.all([...this.targets].map(target => target.rename?.()));
    return { threads: [...this.targets].map(({ id, name }) => ({ id, name })) };
  },
  stackTrace(args) { return this.stack(args); },
  scopes(args) { return this.scopes(args); },
  variables(args) { return this.variables(args); },
  evaluate(args) { return this.evaluate(args); },
  setVariable(args) { return this.setVariable(args); },
  setExpression(args) { return this.setExpression(args); },
  exceptionInfo(args) { return this.exceptionInfo(args); },
  breakpointLocations(args) { return this.places(args); },
  stepInTargets(args) { return this.calls(args); },
  completions(args) { return completions(this, args); },
  async continue({ threadId }) { await this.target(threadId).go('resume'); return { allThreadsContinued: false }; },
  async next({ threadId }) { await this.target(threadId).go('stepOver'); return {}; },
  async stepIn({ threadId, targetId }) {
    const place = targetId === undefined ? undefined : this.intoCalls?.[targetId];
    if (place) await this.target(threadId).goInto({ scriptId: place.scriptId, lineNumber: place.lineNumber, columnNumber: place.columnNumber });
    else await this.target(threadId).go('stepInto');
    return {};
  },
  async stepOut({ threadId }) { await this.target(threadId).go('stepOut'); return {}; },
  async pause({ threadId }) { await this.target(threadId).pause(); return {}; },
  async restartFrame({ frameId }) {
    const { target, call } = this.frame(frameId);
    if (!call) throw new Error("This function can't start again.");
    await target.again(call.callFrameId);
    return {};
  },
  async source({ source, sourceReference }) {
    const found = this.sources.byRef(source?.sourceReference || sourceReference);
    const content = await found?.text();
    if (typeof content !== 'string') throw new Error('Unable to retrieve source content');
    return { content, mimeType: /\.tsx?$/.test(found.path ?? '') ? 'text/typescript' : 'text/javascript' };
  },
  loadedSources() {
    const all = new Map();
    for (const { scripts } of this.targets) {
      for (const script of scripts.values()) {
        for (const source of script.map ? script.map.sources.map((_, i) => this.sources.ofMap(script.map, i)) : script.url ? [this.sources.ofScript(script)] : []) all.set(source, this.sources.describe(source));
      }
    }
    return { sources: [...all.values()] };
  },
  async restart({ arguments: config }) {
    await this.program.restart(config);
    return {};
  },
  async terminate() {
    await this.saveProfiles();
    await this.program.end();
    return {};
  },
  async startProfile({ threadId, ...options }) { return { file: await this.profile(threadId, options) }; },
  async stopProfile({ threadId }) {
    const running = [...this.targets].filter(({ id, profile }) => profile && (threadId === undefined || id === threadId));
    if (!running.length) throw new Error('No profile is running.');
    return { files: await Promise.all(running.map(({ profile }) => profile.stop())) };
  },
  async disconnect({ terminateDebuggee = this.config?.request !== 'attach' }) {
    await this.saveProfiles();
    if (terminateDebuggee) await this.program?.end();
    else await this.detach();
    this.finish();
    return {};
  },
  async toggleSkipFileStatus({ resource, sourceReference }) {
    await this.toggleSkip(this.sources.find({ path: resource, sourceReference }));
    return {};
  },
};
