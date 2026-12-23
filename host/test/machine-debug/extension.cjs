// A debugger for a small machine: named words in memory, a few instructions
// for each line of a program, and traps.
//
//   set NAME N    add NAME N    print NAME    trap TEXT    nop
const { readFileSync } = require('node:fs');
const vscode = require('vscode');
const { commands, debug, window } = vscode;

const BOOT = 0xf00, CODE = 0x1000, DATA = 0x2000, SIZE = 0x400, TEXT = 0x20;
const hex = n => '0x' + n.toString(16).padStart(4, '0');
const modes = [
  { mode: 'software', label: 'Software', description: 'As many as you like', appliesTo: ['source', 'exception', 'data', 'instruction'] },
  { mode: 'hardware', label: 'Hardware', description: 'Only four of them', appliesTo: ['source', 'exception', 'instruction'] },
];

function load(program) {
  const names = [], code = [];
  const place = name => {
    if (!names.includes(name)) names.push(name);
    return DATA + 4 * names.indexOf(name);
  };
  readFileSync(program, 'utf8').split(/\r?\n/).forEach((text, i) => {
    const [op, name, ...rest] = text.trim().split(/\s+/);
    const add = (text, act) => code.push({ text, line: i + 1, act });
    if (op === 'set') {
      const at = place(name), n = Number(rest[0]);
      add('mov r0, #' + n, m => { m.r0 = n; });
      add('str r0, [' + hex(at) + ']', m => m.write(at, m.r0));
    } else if (op === 'add') {
      const at = place(name), n = Number(rest[0]);
      add('ldr r0, [' + hex(at) + ']', m => { m.r0 = m.read(at); });
      add('add r0, #' + n, m => { m.r0 += n; });
      add('str r0, [' + hex(at) + ']', m => m.write(at, m.r0));
    } else if (op === 'print') {
      const at = place(name);
      add('ldr r0, [' + hex(at) + ']', m => { m.r0 = m.read(at); });
      add('out r0', m => m.print(String(m.r0)));
    } else if (op === 'trap') add('trap', () => [name, ...rest].join(' '));
    else if (op === 'nop') add('nop', () => {});
  });
  return { names, code };
}

function createDebugAdapterDescriptor({ configuration }) {
  const emitter = new vscode.EventEmitter();
  const { program } = configuration;
  const { names, code } = load(program);
  const memory = Buffer.alloc(SIZE);
  memory.write('Hello, machine!', TEXT);
  const requests = [];
  let seq = 0, pc = 0, launch, trapped, timer, trapFilter, touched = [], supportsMemoryEvent = false;
  let lines = [], instructions = [], data = [];
  const send = message => emitter.fire({ seq: ++seq, ...message });
  const event = (event, body = {}) => send({ type: 'event', event, body });
  const machine = {
    r0: 0,
    read(at) { touched.push(['read', at]); return memory.readInt32LE(at - DATA); },
    write(at, n) { touched.push(['write', at]); memory.writeInt32LE(n, at - DATA); },
    print(text) { event('output', { category: 'stdout', output: text + '\n' }); },
  };
  const at = index => CODE + 4 * index;
  const word = name => memory.readInt32LE(4 * names.indexOf(name));
  // A condition compares a name with a number, as in "a > 3".
  const holds = condition => {
    const [name, op, n] = (condition ?? '').trim().split(/\s+/);
    if (!op) return true;
    const x = word(name), y = Number(n);
    return op === '==' ? x === y : op === '>' ? x > y : op === '<' ? x < y : false;
  };
  const passes = point => holds(point.condition) && (!point.hitCondition || ++point.hits === Number(point.hitCondition));
  const stop = (reason, more) => {
    clearTimeout(timer);
    event('stopped', { reason, threadId: 1, allThreadsStopped: true, ...more });
  };
  function points() {
    const { line } = code[pc];
    if (code[pc - 1]?.line !== line) {
      const hit = lines.filter(point => point.line === line && passes(point));
      if (hit.length) return stop('breakpoint', { hitBreakpointIds: hit.map(point => point.id) }), true;
    }
    const hit = instructions.filter(point => point.at === at(pc) && passes(point));
    if (hit.length) return stop('instruction breakpoint', { hitBreakpointIds: hit.map(point => point.id) }), true;
    return false;
  }
  /** Run until the test says so. The place where it starts never stops it. */
  function run(until, first = true) {
    for (;; first = false) {
      if (pc >= code.length) {
        event('exited', { exitCode: 0 });
        return event('terminated');
      }
      if (!first && (points() || until?.())) return;
      touched = [];
      const failure = trapped ? undefined : code[pc].act(machine);
      trapped = undefined;
      if (failure != null && trapFilter && (!trapFilter.condition || failure.includes(trapFilter.condition))) {
        trapped = failure;
        return stop('exception', { text: failure });
      }
      pc++;
      const hit = data.filter(point => touched.some(([kind, place]) =>
        place + 4 > point.at && place < point.at + point.bytes && point.accessType.toLowerCase().includes(kind)) && passes(point));
      if (hit.length && pc < code.length) return stop('data breakpoint', { hitBreakpointIds: hit.map(point => point.id) });
    }
  }
  const paused = reason => () => { stop(reason); return true; };
  function step({ granularity }) {
    if (granularity === 'instruction') return run(paused('step'));
    const { line } = code[pc];
    return run(() => code[pc].line !== line && paused('step')());
  }
  function row(address) {
    if (address < BOOT || address >= at(code.length)) return { address: hex(Math.max(0, address)), instruction: '??', presentationHint: 'invalid' };
    const boot = address < CODE;
    const item = boot ? { text: 'nop' } : code[(address - CODE) / 4];
    const source = boot ? undefined : { name: 'demo', path: program };
    return { address: hex(address), instructionBytes: 'e1 00 00 ' + (address & 255).toString(16).padStart(2, '0'), instruction: item.text,
      symbol: address === BOOT ? 'boot' : address === CODE ? 'main' : undefined,
      location: source, line: item.line, column: 1, endLine: item.line };
  }
  const own = (list, make) => ({ breakpoints: list.map((raw, i) => {
    const point = { ...raw, hits: 0, id: raw.id ?? i + 1 };
    const message = make(point);
    return message ? { id: point.id, verified: false, message } : { id: point.id, verified: true, line: raw.line };
  }) });
  const reach = (id, bytes = 4) => {
    const [place, count] = id.split('+');
    return { at: Number(place), bytes: Number(count ?? bytes) };
  };
  function answer(command, args) {
    switch (command) {
      case 'initialize':
        supportsMemoryEvent = args.supportsMemoryEvent === true;
        setImmediate(() => event('initialized'));
        return { supportsConfigurationDoneRequest: true, supportsConditionalBreakpoints: true, supportsHitConditionalBreakpoints: true,
          supportsExceptionInfoRequest: true, supportsExceptionFilterOptions: true, supportsDataBreakpoints: true,
          supportsDataBreakpointBytes: true, supportsInstructionBreakpoints: true, supportsDisassembleRequest: true,
          supportsReadMemoryRequest: true, supportsWriteMemoryRequest: true, supportsSteppingGranularity: true,
          supportsSetVariable: true, breakpointModes: modes,
          exceptionBreakpointFilters: [
            { filter: 'trap', label: 'Traps', description: 'Stop at a trap', default: true, supportsCondition: true, conditionDescription: 'A part of its text' },
            { filter: 'overflow', label: 'Overflows', description: 'Stop when a number is too large' },
          ], ...configuration.caps };
      case 'setExceptionBreakpoints':
        trapFilter = args.filterOptions?.find(filter => filter.filterId === 'trap');
        return { breakpoints: (args.filterOptions ?? args.filters).map(() => ({ verified: true })) };
      case 'setBreakpoints':
        lines = [];
        return own(args.breakpoints, point => {
          if (!code.some(({ line }) => line === point.line)) return 'No code in this line';
          point.id = 100 + point.line;
          lines.push(point);
        });
      case 'setInstructionBreakpoints':
        instructions = [];
        return own(args.breakpoints, point => {
          point.at = Number(point.instructionReference) + (point.offset ?? 0);
          if (point.at < CODE || point.at >= at(code.length)) return 'No instruction here';
          point.id = point.at;
          instructions.push(point);
        });
      case 'dataBreakpointInfo': {
        const { name } = args;
        const accessTypes = ['read', 'write', 'readWrite'];
        if (args.asAddress) {
          const start = Number(name);
          if (start < DATA || start >= DATA + SIZE) return { dataId: null, description: 'No memory at ' + name };
          return { dataId: hex(start) + '+' + args.bytes, description: hex(start), accessTypes, canPersist: true };
        }
        return names.includes(name) ? { dataId: hex(DATA + 4 * names.indexOf(name)), description: name, accessTypes, canPersist: true }
          : { dataId: null, description: 'Only words can be watched' };
      }
      case 'setDataBreakpoints':
        data = [];
        return own(args.breakpoints, point => {
          Object.assign(point, reach(point.dataId), { accessType: point.accessType ?? 'write' });
          data.push(point);
        });
      case 'threads': return { threads: [{ id: 1, name: 'Machine' }] };
      case 'stackTrace': return { stackFrames: [
        { id: 1, name: 'main', source: { name: 'demo', path: program }, line: code[pc].line, column: 1, instructionPointerReference: hex(at(pc)) },
        { id: 2, name: 'boot', line: 0, column: 0, presentationHint: 'normal', instructionPointerReference: hex(BOOT + 8) },
      ], totalFrames: 2 };
      case 'exceptionInfo': return { exceptionId: 'Trap', breakMode: 'always', description: trapped, details: {
        typeName: 'Trap', message: trapped,
        stackTrace: 'Trap: ' + trapped + '\n    at main (' + program + ':' + code[pc].line + ':3)\n    at boot (https://example.com/boot.html)' } };
      case 'scopes': return { scopes: args.frameId === 1 ? [{ name: 'Words', variablesReference: 1, expensive: false }] : [] };
      case 'variables': return { variables: names.map(name => ({ name, value: String(word(name)), type: 'word', evaluateName: name,
        variablesReference: 0, memoryReference: hex(DATA + 4 * names.indexOf(name)) })) };
      case 'evaluate': {
        if (!names.includes(args.expression)) throw new Error('Unknown word ' + args.expression);
        return { result: String(word(args.expression)), type: 'word', variablesReference: 0,
          memoryReference: hex(DATA + 4 * names.indexOf(args.expression)) };
      }
      case 'setVariable':
        memory.writeInt32LE(Number(args.value) | 0, 4 * names.indexOf(args.name));
        if (supportsMemoryEvent) event('memory', { memoryReference: hex(DATA + 4 * names.indexOf(args.name)), offset: 0, count: 4 });
        return { value: args.value };
      case 'readMemory': {
        const start = Number(args.memoryReference) + (args.offset ?? 0);
        const from = Math.max(start, DATA), to = Math.min(start + args.count, DATA + SIZE);
        if (from !== start || from >= to) return { address: hex(Math.max(0, start)), unreadableBytes: args.count };
        const part = memory.subarray(from - DATA, to - DATA);
        return { address: hex(from), data: part.toString('base64'), unreadableBytes: args.count - part.length };
      }
      case 'writeMemory': {
        const start = Number(args.memoryReference) + (args.offset ?? 0) - DATA;
        const bytes = Buffer.from(args.data, 'base64');
        if (start < 0 || start + bytes.length > SIZE) throw new Error('This memory cannot be written');
        bytes.copy(memory, start);
        return { bytesWritten: bytes.length };
      }
      case 'disassemble': {
        const start = Number(args.memoryReference) + (args.offset ?? 0) + 4 * (args.instructionOffset ?? 0);
        return { instructions: Array.from({ length: args.instructionCount }, (_, i) => row(start + 4 * i)) };
      }
      case 'requests': return { requests: requests.splice(0) };
      default: return {};
    }
  }
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: emitter.event,
    dispose: () => clearTimeout(timer),
    handleMessage(request) {
      const { command, arguments: args } = request;
      if (/^set|Info$|^disassemble$|Memory$|^(next|stepIn|stepOut|initialize)$/.test(command)) requests.push({ command, ...args });
      const reply = (body, message) => send({ type: 'response', request_seq: request.seq, command, success: !message, message, body });
      if (command === 'launch') {
        launch = reply;
        return;
      }
      let body;
      try { body = answer(command, args); } catch (error) { return reply(undefined, error.message); }
      if (command === 'configurationDone') launch({});
      reply(body);
      if (command === 'configurationDone') {
        if (configuration.stopOnEntry) stop('entry');
        else timer = setTimeout(() => points() || run(), 20);
      } else if (command === 'continue') run();
      else if (['next', 'stepIn', 'stepOut'].includes(command)) step(args);
    },
  });
}

exports.activate = context => context.subscriptions.push(
  debug.registerDebugAdapterDescriptorFactory('machine', { createDebugAdapterDescriptor }),
  commands.registerCommand('machine.requests', async () => {
    const { requests } = await debug.activeDebugSession.customRequest('requests');
    window.showInformationMessage(JSON.stringify(requests));
  }),
);
