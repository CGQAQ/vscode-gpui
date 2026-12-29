// A debugger that says on which computer it runs. It stops at the first
// breakpoint, and every answer has something of its own computer in it.
const { readFileSync } = require('node:fs');
const { basename, dirname, isAbsolute, join } = require('node:path');

const side = process.env.CODE_GPUI_SIDE ?? 'here';
// Windows spells a drive in both ways.
const same = path => String(path).replace(/^[A-Z]:/, drive => drive.toLowerCase());

/** `send` gets the messages to the editor. The result takes those from there. */
exports.connect = (send, kind) => {
  const lines = new Map();
  let seq = 0, config = {}, request = 'launch', pid;
  const event = (name, body) => send({ seq: ++seq, type: 'event', event: name, body });
  const say = text => event('output', { category: 'stdout', output: text + '\n', source: { path: config.program }, line: 2 });
  // Only a program of this computer can read the file.
  const text = path => {
    try { return readFileSync(path, 'utf8').split('\n')[0]; } catch (error) { return error.code; }
  };
  const go = () => {
    const [line] = lines.get(same(config.program)) ?? [];
    if (line) event('stopped', { reason: 'breakpoint', threadId: 1 });
  };
  return message => {
    const { command, arguments: args = {} } = message;
    if (message.type === 'response') {
      pid = message.body?.shellProcessId;
      say(message.success ? `The program has a number: ${pid > 0}.` : 'No terminal: ' + message.message);
      return go();
    }
    const respond = body => send({ seq: ++seq, type: 'response', request_seq: message.seq, command, success: true, body });
    switch (command) {
      case 'initialize':
        respond({ supportsConfigurationDoneRequest: true, supportsLoadedSourcesRequest: true, supportsBreakpointLocationsRequest: true,
          supportsDisassembleRequest: true, supportsReadMemoryRequest: true, supportsEvaluateForHovers: true });
        return event('initialized');
      case 'launch':
      case 'attach':
        config = args;
        request = command;
        return respond({});
      case 'setBreakpoints':
        lines.set(same(args.source.path), args.breakpoints.map(({ line }) => line));
        return respond({ breakpoints: args.breakpoints.map(({ line }, id) => ({ id, line, verified: isAbsolute(args.source.path), source: args.source })) });
      case 'breakpointLocations': return respond({ breakpoints: isAbsolute(args.source.path) ? [{ line: args.line, column: 3 }] : [] });
      case 'configurationDone':
        respond({});
        say(`The ${kind} runs ${side}. ${basename(config.program ?? '')} begins with ${text(config.program)}`);
        if (request === 'attach') say('Attached to ' + config.processId);
        if (config.url) say('Listening on ' + config.url);
        if (['integratedTerminal', 'externalTerminal'].includes(config.console)) {
          return send({ seq: ++seq, type: 'request', command: 'runInTerminal', arguments: { kind: config.console.slice(0, -8), title: 'Boxed',
            cwd: config.cwd, args: [process.execPath, join(__dirname, 'program.cjs'), 'two words'], env: { BOXED: 'yes', CODE_GPUI_ONLY_HERE: null } } });
        }
        return go();
      case 'threads': return respond({ threads: [{ id: 1, name: 'main' }] });
      case 'stackTrace': return respond({ stackFrames: [
        { id: 1, name: 'main', line: lines.get(same(config.program))?.[0] ?? 1, column: 1, source: { path: config.program }, instructionPointerReference: '0x10' },
        { id: 2, name: 'gone', line: 1, column: 1, source: { path: 'lib/gone.js' } },
        { id: 3, name: 'made', line: 1, column: 1, source: { name: 'made.js', path: '<made>/made.js', sourceReference: 7 } },
      ] });
      case 'source': return respond({ content: '// made ' + side + '\n', mimeType: 'text/javascript' });
      case 'scopes': return respond({ scopes: [{ name: 'Local', variablesReference: 1, expensive: false }] });
      case 'variables': return respond({ variables: args.variablesReference === 1 ? [{ name: 'side', value: side, variablesReference: 0, memoryReference: '0x20' }] : [] });
      case 'evaluate': return respond({ result: args.expression === 'config' ? JSON.stringify(config) : args.context === 'hover' ? JSON.stringify(args.source?.path) : side, variablesReference: 0 });
      case 'loadedSources': return respond({ sources: [{ path: config.program }, { path: join(dirname(config.program), 'lib', 'part.js') }, { path: 'lib/gone.js' }] });
      case 'disassemble': return respond({ instructions: Array.from({ length: args.instructionCount }, (_, i) => ({
        address: '0x' + (16 + args.instructionOffset + i).toString(16), instruction: 'nop', line: 2, ...!i && { location: { path: config.program } } })) });
      case 'readMemory': return respond({ address: args.memoryReference, data: Buffer.from(side).toString('base64') });
      case 'continue':
        respond({ allThreadsContinued: true });
        return event('terminated');
      default: return respond({});
    }
  };
};

/** The way that a program or a server talks. */
exports.serve = (input, output, kind) => {
  let data = Buffer.alloc(0);
  const receive = exports.connect(message => {
    const text = Buffer.from(JSON.stringify(message));
    output.write(`Content-Length: ${text.length}\r\n\r\n`);
    output.write(text);
  }, kind);
  input.on('data', chunk => {
    data = Buffer.concat([data, chunk]);
    for (;;) {
      const at = data.indexOf('\r\n\r\n'), size = at < 0 ? NaN : Number(/Content-Length: (\d+)/.exec(data.toString('latin1', 0, at))?.[1]);
      if (!(data.length >= at + 4 + size)) return;
      const message = JSON.parse(data.toString('utf8', at + 4, at + 4 + size));
      data = data.subarray(at + 4 + size);
      receive(message);
      if (message.command === 'disconnect') setTimeout(() => input === process.stdin ? process.exit() : output.end(), 20);
    }
  });
};

if (require.main === module) exports.serve(process.stdin, process.stdout, 'program');
