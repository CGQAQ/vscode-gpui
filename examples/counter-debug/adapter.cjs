// A standalone Debug Adapter Protocol server over stdin/stdout. The tiny
// language supports signed integer addition, subtraction and printing only.
const { readFileSync } = require('node:fs');
let seq = 0;
function send(message) {
  const body = JSON.stringify({ seq: ++seq, ...message });
  process.stdout.write('Content-Length: ' + Buffer.byteLength(body) + '\r\n\r\n' + body);
}
const event = (event, body) => send({ type: 'event', event, body });
const LOCALS = 1, PROGRAM = 2, NEXT = 3;

let config, lines, line = 1, count = 0, timer;
// The programs can stop before an instruction and before its number is read.
const places = text => {
  const operand = /^(\s*(?:add|sub) )-?\d+\s*$/.exec(text);
  return operand ? [1, operand[1].length + 1] : [1];
};
// What a client can show and evaluate. The next instruction is found only on
// request, like a getter of an object.
const values = {
  count: () => ({ value: String(count), type: 'number', variablesReference: 0 }),
  program: () => ({ value: '{…}', type: 'object', variablesReference: PROGRAM }),
  'program.line': () => ({ value: String(line), type: 'number', variablesReference: 0 }),
  'program.next': () => ({ value: lines[line - 1].trim(), type: 'string', variablesReference: 0 }),
};
function children(reference) {
  const read = expression => ({ name: expression.split('.').pop(), evaluateName: expression, ...values[expression]() });
  const readOnly = expression => ({ ...read(expression), presentationHint: { attributes: ['readOnly'] } });
  switch (reference) {
    case LOCALS: return [read('count'), readOnly('program')];
    case PROGRAM: return [readOnly('program.line'),
      { name: 'next', value: '(...)', variablesReference: NEXT, presentationHint: { lazy: true } }];
    case NEXT: return [readOnly('program.next')];
    default: return [];
  }
}
function evaluate({ expression, context }) {
  const found = Object.hasOwn(values, expression) && values[expression]();
  if (!found) return;
  // A copy has the whole object. The list only says that there is one.
  const whole = expression === 'program' && context === 'clipboard';
  const { value, ...rest } = found;
  return { ...rest, result: whole ? JSON.stringify({ line, next: lines[line - 1].trim() }, null, 2) : value };
}
// Store the pre-instruction count, any actual breakpoint stop, and only
// the hit counters changed since the previous instruction.
const history = [];
let checkpoint, hits = [];
const points = new Map();
const functions = [];
const data = [];
// This sample interprets only its own tiny language, never JavaScript.
const comparisons = {
  '==': n => count === n, '!=': n => count !== n, '>': n => count > n,
  '>=': n => count >= n, '<': n => count < n, '<=': n => count <= n,
};
function checkPoint(point) {
  if (!point) return false;
  if (point.test && !point.test()) return false;
  if (point.hitCondition) {
    hits.push(point);
    if (++point.hits !== Number(point.hitCondition)) return false;
  }
  if (!point.logMessage) return true;
  event('output', { category: 'console', output: point.logMessage.replaceAll('{count}', String(count)) + '\n' });
  return false;
}
function stop(reason, hitBreakpointIds) {
  clearTimeout(timer);
  if (reason.endsWith('breakpoint')) checkpoint = reason;
  event('stopped', { reason, threadId: 1, allThreadsStopped: true, ...(hitBreakpointIds?.length && { hitBreakpointIds }) });
}
function run(step, skipCurrent = false) {
  if (line > lines.length) {
    event('exited', { exitCode: 0 });
    event('terminated');
    return;
  }
  const instruction = lines[line - 1].trim();
  const op = /^(add|sub) (-?\d+)$/.exec(instruction);
  const name = op?.[1] ?? (instruction === 'print' ? 'print' : undefined);
  if (!skipCurrent) {
    // This sample runs a line at once, so all its places stop at the line.
    const hit = (points.get(line) ?? []).filter(checkPoint);
    const sourceStop = hit.length > 0;
    let functionStop = false;
    for (const bp of functions) {
      if (bp.name === name && checkPoint(bp)) functionStop = true;
    }
    if (sourceStop || functionStop) return stop(sourceStop ? 'breakpoint' : 'function breakpoint', hit.map(point => point.id));
  }
  history.push({ count, checkpoint, hits });
  hits = [];
  checkpoint = undefined;
  line++;
  if (op) count += (op[1] === 'sub' ? -1 : 1) * Number(op[2]);
  if (instruction === 'print') {
    event('output', { category: 'stdout', output: String(count) + '\n' });
    event('counterOutput', { value: count });
  }
  // Reads include the implicit read in an arithmetic operation. Stop after
  // the instruction, so the current value and next source line are visible.
  let dataStop = false;
  for (const bp of data) {
    const read = op || instruction === 'print';
    if ((bp.accessType === 'write' ? op : read) && checkPoint(bp)) dataStop = true;
  }
  if (dataStop) return stop('data breakpoint');
  if (step && line <= lines.length) return stop('step');
  timer = setTimeout(run, 40, false);
}

function rewind(step) {
  do {
    for (const point of hits) point.hits--;
    ({ count, checkpoint, hits } = history.pop());
    line--;
  } while (!step && history.length && !checkpoint);
  stop(step ? 'step' : checkpoint ?? 'entry');
}

function handle({ seq: request_seq, command, arguments: args }) {
  const respond = (body = {}, message) => send({
    type: 'response', request_seq, command, success: !message, body, message,
  });
  try {
    switch (command) {
      case 'initialize': return respond({
        supportsCompletionsRequest: true, supportsConfigurationDoneRequest: true, supportsConditionalBreakpoints: true,
        supportsHitConditionalBreakpoints: true, supportsLogPoints: true, supportsFunctionBreakpoints: true,
        supportsEvaluateForHovers: true, supportsStepBack: true, supportsDataBreakpoints: true, supportsSetVariable: true, supportsSetExpression: true,
        supportsBreakpointLocationsRequest: true, supportsClipboardContext: true,
      });
      case 'breakpointLocations':
        return respond({ breakpoints: args.source.path === config.program && args.line <= lines.length
          ? places(lines[args.line - 1]).map(column => ({ line: args.line, column })) : [] });
      case 'launch':
        config = args;
        lines = readFileSync(config.program, 'utf8').trimEnd().split(/\r?\n/);
        count = config.initialValue;
        respond();
        return event('initialized');
      case 'dataBreakpointInfo':
        return respond((args.variablesReference === LOCALS || args.frameId === 7) && args.name === 'count'
          ? { dataId: 'counter:count', description: 'count', accessTypes: ['write', 'read', 'readWrite'], canPersist: true }
          : { dataId: null, description: 'Only count can be monitored' });
      case 'setDataBreakpoints':
      case 'setFunctionBreakpoints':
      case 'setBreakpoints': {
        const byName = command === 'setFunctionBreakpoints';
        const byData = command === 'setDataBreakpoints';
        if (byData) data.length = 0;
        else if (byName) functions.length = 0;
        else if (args.source.path === config.program) points.clear();
        return respond({ breakpoints: args.breakpoints.map((bp, index) => {
          const { line, condition, hitCondition } = bp;
          const match = /^count\s*(==|!=|>=|<=|>|<)\s*(-?\d+)$/.exec(condition?.trim());
          let message;
          if (byData && (bp.dataId !== 'counter:count' || !['read', 'write', 'readWrite'].includes(bp.accessType))) {
            message = 'Unsupported counter data breakpoint';
          } else if (byName && !['add', 'sub', 'print'].includes(bp.name)) message = 'Unknown counter function';
          else if (!byName && !byData && (args.source.path !== config.program || line > lines.length)) message = 'Outside the program';
          else if (condition && !match) message = 'Compare count to an integer, e.g. count >= 2';
          else if (hitCondition && !/^[1-9]\d*$/.test(hitCondition)) message = 'Enter a positive hit count';
          if (!message) {
            const point = { ...bp, id: line * 100 + (bp.column ?? 0), hits: 0, test: match && (() => comparisons[match[1]](Number(match[2]))) };
            if (byData) data.push(point);
            else if (byName) functions.push(point);
            else points.set(line, [...(points.get(line) ?? []), point]);
          }
          return { verified: !message, line, id: byData ? lines.length + 1 + 2 * index : byName ? lines.length + 2 + 2 * index : line * 100 + (bp.column ?? 0),
            column: bp.column, message };
        }) });
      }
      case 'configurationDone':
        respond();
        return config.stopOnEntry && !config.noDebug ? stop('entry') : run(false);
      case 'threads': return respond({ threads: [{ id: 1, name: 'Counter' }] });
      case 'stackTrace': return respond({ stackFrames: [
        { id: 7, name: 'main', source: { path: config.program }, line, column: 1 },
      ] });
      case 'scopes': return respond({ scopes: [{ name: 'Locals', variablesReference: LOCALS, expensive: false }] });
      case 'variables': return respond({ variables: children(args.variablesReference) });
      case 'setVariable':
      case 'setExpression': {
        const target = command === 'setVariable'
          ? args.variablesReference === LOCALS && args.name === 'count'
          : args.frameId === 7 && args.expression === 'count';
        if (!target || !/^-?\d+$/.test(args.value) || !Number.isSafeInteger(Number(args.value))) {
          return respond({}, 'Set count to a safe integer');
        }
        count = Number(args.value);
        return respond({ value: String(count), type: 'number', variablesReference: 0 });
      }
      case 'counter': return respond({ count });
      case 'completions': {
        const prefix = args.text.slice(0, args.column - 1);
        return respond({ targets: args.frameId === 7 && 'count'.startsWith(prefix) ?
          [{ label: 'count', type: 'variable', detail: 'Counter value', length: prefix.length }] : [] });
      }
      case 'evaluate': {
        const found = evaluate(args);
        return found ? respond(found) : respond({}, 'Only count and program are available');
      }
      case 'stepBack': case 'reverseContinue':
        if (!history.length) return respond({}, 'Already at the start of the program');
        respond();
        return rewind(command === 'stepBack');
      case 'next': case 'stepIn': case 'stepOut': case 'continue':
        respond({ allThreadsContinued: true });
        return run(command !== 'continue', true);
      case 'pause': respond(); return stop('pause');
      case 'disconnect':
        clearTimeout(timer);
        respond();
        return;
      default: respond({}, 'Unsupported request: ' + command);
    }
  } catch (error) { respond({}, error.message); }
}

let input = Buffer.alloc(0);
process.stdin.on('data', chunk => {
  input = Buffer.concat([input, chunk]);
  for (;;) {
    const offset = input.indexOf('\r\n\r\n');
    if (offset < 0) break;
    const size = Number(/Content-Length: (\d+)/i.exec(input.toString('ascii', 0, offset))[1]);
    const start = offset + 4;
    if (input.length < start + size) break;
    const message = JSON.parse(input.toString('utf8', start, start + size));
    input = input.subarray(start + size);
    handle(message);
  }
});
