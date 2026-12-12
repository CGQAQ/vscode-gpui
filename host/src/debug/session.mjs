// The upstream Node host runs executable and inline adapters. This endpoint
// owns the DAP client sequence, request lifetimes and the native view model.
import { randomUUID } from 'node:crypto';
import { URI } from 'vs/base/common/uri.js';

function sourcePath(path) {
  if (typeof path === 'string') return path;
  return path?.scheme === 'file' ? URI.revive(path).fsPath : undefined;
}

export class Session {
  #seq = 0;
  #pending = new Map();
  #epoch = 0;
  #stopping = false;
  #configured = false;
  #initialized = false;
  #launchSent = false;
  #launched = false;
  #paused = false;
  #thread;
  #frame;
  #frames = [];
  #capabilities = {};

  unsupported(point) {
    if (point.condition && !this.#capabilities.supportsConditionalBreakpoints) return 'conditional breakpoints';
    if (point.hitCondition && !this.#capabilities.supportsHitConditionalBreakpoints) return 'hit counts';
    if (point.logMessage && !this.#capabilities.supportsLogPoints) return 'logpoints';
  }

  constructor({ api, handle, config, folderUri, publish, configure, ended }) {
    this.api = api;
    this.handle = handle;
    this.publish = publish;
    this.configure = configure;
    this.ended = ended;
    this.dto = {
      id: randomUUID(), type: config.type, name: config.name || config.type,
      folderUri, configuration: config,
    };
  }

  get id() { return this.dto.id; }
  get stopping() { return this.#stopping; }
  get configured() { return this.#configured && !this.#stopping; }

  #state(status, reason) {
    this.publish({ kind: 'state', name: this.dto.name, status, reason });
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
      const timer = setTimeout(() => finish(new Error('Debug adapter timed out on ' + command)), timeout);
      this.#pending.set(seq, finish);
      this.api.$sendDAMessage(this.handle, { type: 'request', command, seq, arguments: args }).catch(finish);
    });
  }

  async start() {
    this.#state('starting');
    await this.api.$startDASession(this.handle, this.dto);
    if (this.#stopping) {
      await this.api.$stopDASession(this.handle);
      return false;
    }
    const capabilities = await this.request('initialize', {
      clientID: 'code-gpui', clientName: 'Code GPUI', adapterID: this.dto.type, locale: 'en',
      linesStartAt1: true, columnsStartAt1: true, pathFormat: 'path', supportsVariableType: true,
      supportsRunInTerminalRequest: false, supportsStartDebuggingRequest: false,
    });
    this.#capabilities = capabilities ?? {};
    await this.api.$acceptDebugSessionStarted(this.dto);
    await this.api.$acceptDebugSessionActiveChanged(this.id);
    const config = this.dto.configuration;
    // Some adapters send initialized before launch. Others defer the launch
    // response until configurationDone, so the two must be able to overlap.
    this.#launchSent = true;
    const launch = this.request(config.request, config).then(() => { this.#launched = true; });
    await Promise.all([launch, this.#configureIfReady()]);
    if (!this.#paused && !this.#stopping) this.#state('running');
    return !this.#stopping;
  }

  async #configureIfReady() {
    if (!this.#launchSent || !this.#initialized || this.#configured || this.#stopping) return;
    this.#configured = true;
    await this.configure();
    if (this.#capabilities.supportsConfigurationDoneRequest) await this.request('configurationDone');
  }

  async receive(message) {
    if (message.type === 'response') {
      this.#pending.get(message.request_seq)?.(
        message.success ? null : new Error(message.message || message.command + ' failed'), message.body);
      return;
    }
    if (this.#stopping) return;
    if (message.type === 'request') {
      // In particular, never spawn a command requested by an adapter.
      return this.api.$sendDAMessage(this.handle, {
        type: 'response', seq: ++this.#seq, request_seq: message.seq,
        command: message.command, success: false, message: 'Unsupported reverse request',
      });
    }
    const body = message.body ?? {};
    switch (message.event) {
      case 'initialized':
        this.#initialized = true;
        return this.#configureIfReady();
      case 'output':
        if (body.category !== 'telemetry') this.publish({ kind: 'output', text: body.output || '' });
        break;
      case 'stopped': return this.#stopAt(body);
      case 'continued': return this.#running();
      case 'exited': this.publish({ kind: 'output', text: 'Process exited with code ' + body.exitCode }); break;
      case 'terminated': return this.stop();
      case 'thread':
      case 'process':
      case 'loadedSource':
      case 'module': break;
      case 'capabilities': Object.assign(this.#capabilities, body.capabilities); break;
      default: await this.api.$acceptDebugSessionCustomEvent(this.id, message);
    }
  }

  async #running() {
    this.#epoch++;
    this.#paused = false;
    this.#frames = [];
    this.#frame = undefined;
    this.#thread = undefined;
    this.#state('running');
    await this.api.$acceptStackFrameFocus(undefined);
  }

  async #stopAt({ reason, threadId }) {
    const epoch = ++this.#epoch;
    this.#paused = true;
    this.#state('paused', reason);
    const thread = threadId ?? (await this.request('threads')).threads?.[0]?.id;
    if (thread == null || epoch !== this.#epoch) return;
    this.#thread = thread;
    const trace = await this.request('stackTrace', { threadId: thread, startFrame: 0, levels: 50 });
    if (epoch !== this.#epoch) return;
    this.#frames = (trace.stackFrames || []).map(frame => ({
      id: frame.id, name: frame.name, path: sourcePath(frame.source?.path),
      line: Math.max(1, frame.line || 1), column: Math.max(1, frame.column || 1),
    }));
    if (this.#frames.length) await this.selectFrame(this.#frames[0].id);
  }

  async selectFrame(id) {
    if (!this.#paused || !this.#frames.some(frame => frame.id === id)) return;
    const epoch = ++this.#epoch;
    this.#frame = id;
    this.publish({ kind: 'stack', frames: this.#frames, selected: id });
    await this.api.$acceptStackFrameFocus({
      kind: 'stackFrame', sessionId: this.id, threadId: this.#thread, frameId: id,
    });
    if (epoch !== this.#epoch) return;
    const { scopes = [] } = await this.request('scopes', { frameId: id });
    if (epoch !== this.#epoch) return;
    this.publish({ kind: 'variables', parent: 0, items: scopes.map(scope => ({
      name: scope.name, value: '', reference: scope.variablesReference,
    })) });
    const locals = scopes.find(scope => !scope.expensive && scope.variablesReference);
    if (locals) await this.variables(locals.variablesReference);
  }

  async variables(reference) {
    if (!this.#paused || !reference) return;
    const epoch = this.#epoch;
    const { variables = [] } = await this.request('variables', { variablesReference: reference });
    if (epoch !== this.#epoch) return;
    const items = variables.slice(0, 500).map(v => ({
      name: v.name, value: String(v.value), reference: v.variablesReference || 0,
    }));
    this.publish({ kind: 'variables', parent: reference, items });
  }

  async evaluate(expression) {
    if (!this.#paused || !expression) return;
    this.publish({ kind: 'output', text: '> ' + expression });
    const { result } = await this.request('evaluate', { expression, frameId: this.#frame, context: 'repl' });
    this.publish({ kind: 'output', text: String(result) });
  }

  async control(action) {
    if (action === 'pause') {
      const threadId = (await this.request('threads')).threads?.[0]?.id;
      if (threadId != null) await this.request('pause', { threadId });
    } else if (this.#paused && this.#thread != null && ['continue', 'next', 'stepIn', 'stepOut'].includes(action)) {
      const epoch = this.#epoch;
      await this.request(action, { threadId: this.#thread });
      if (epoch === this.#epoch) await this.#running();
    }
  }

  async stop(disconnect = true) {
    if (this.#stopping) return;
    this.#stopping = true;
    this.#epoch++;
    if (disconnect) {
      const terminateDebuggee = this.dto.configuration.request === 'launch';
      await this.request('disconnect', { terminateDebuggee }, 500).catch(() => {});
    }
    for (const finish of this.#pending.values()) finish(new Error('Debug session ended'));
    try {
      // Keep extension lifecycle events paired even when adapter disposal fails.
      try {
        await this.api.$stopDASession(this.handle);
      } finally {
        await this.api.$acceptStackFrameFocus(undefined);
        await this.api.$acceptDebugSessionActiveChanged(undefined);
        await this.api.$acceptDebugSessionTerminated(this.dto);
      }
    } finally {
      this.#state('idle');
      this.ended(this.#launched);
    }
  }
}
