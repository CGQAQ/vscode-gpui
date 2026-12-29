const vscode = require('vscode');
const { commands, debug, window } = vscode;
let stoppedControls;

// Independent thread stacks intentionally reuse references. Switches must
// reload scopes and ignore late replies even when every ID matches.
function createDebugAdapterDescriptor({ configuration }) {
  const emitter = new vscode.EventEmitter();
  let seq = 0, launch, selected, pendingStack, pendingList, pendingResume, pendingTargets;
  const controls = [];
  let pendingBind, pendingCompletions, pendingHover, cursorLine = 1;
  const threads = new Map([[0, 'Main'], [7, 'Worker']]);
  const send = msg => emitter.fire({ seq: ++seq, ...msg });
  const emit = (event, body) => send({ type: 'event', event, body });
  const output = text => emit('output', { output: text });
  const done = (req, body) => send({
    type: 'response', request_seq: req.seq, command: req.command, success: true, body,
  });
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: emitter.event,
    dispose: () => { stoppedControls = controls; emitter.dispose(); },
    handleMessage(request) {
      const { command, arguments: args } = request;
      const reply = body => done(request, body);
      switch (command) {
        case 'initialize':
          emit('initialized');
          return reply({ supportsConfigurationDoneRequest: true,
            supportsConditionalBreakpoints: !!configuration.cursor,
            supportsGotoTargetsRequest: !!configuration.jump,
            supportsCompletionsRequest: !!configuration.console,
            supportsANSIStyling: configuration.styling,
            supportsEvaluateForHovers: !!configuration.hover,
            supportsCancelRequest: !!configuration.cancel,
            supportsStepBack: !!configuration.reverse,
            supportsRestartFrame: !!configuration.frameControl,
            supportsDelayedStackTraceLoading: !!configuration.paged,
            supportsStepInTargetsRequest: !!configuration.frameControl,
            supportsSingleThreadExecutionRequests: !configuration.legacy });
        case 'launch':
          launch = request;
          return;
        case 'configurationDone':
          reply();
          done(launch);
          return;
        case 'threads': {
          const rows = [...threads].map(([id, name]) => ({ id, name }));
          if (configuration.rejectList) return send({ type: 'response', request_seq: request.seq,
            command, success: false, message: 'No directory' });
          if (pendingList === true) {
            pendingList = () => reply({ threads: rows });
            return output('Directory pending');
          }
          return reply({ threads: rows });
        }
        case 'stackTrace': {
          const id = selected = args.threadId;
          const totalFrames = configuration.emptyStack ? 0 : configuration.paged ? 52 : 2;
          const frames = Array.from({ length: totalFrames }, (_, n) => ({
            id: n, name: threads.get(id) + ' frame ' + n, line: cursorLine, column: 1,
            source: configuration.cursor ? { name: 'demo', path: configuration.cursor,
              sourceReference: configuration.reference || 0, adapterData: { opaque: true } } : undefined,
            canRestart: n === 1 ? false : undefined, presentationHint: n === 2 ? 'subtle' : undefined,
          }));
          const start = args.startFrame || 0;
          const stackFrames = frames.slice(start, start + (args.levels || totalFrames));
          if (!pendingStack && ((configuration.delayStack && id === 7) || (configuration.delayPage && start))) {
            pendingStack = () => reply({ stackFrames, totalFrames });
            return output('Stack pending');
          }
          return reply({ stackFrames, totalFrames });
        }
        case 'scopes': return reply({ scopes: configuration.inlineScopes ? [
          { name: 'Outer', variablesReference: 31, line: 1, column: 1, endLine: 10, endColumn: 1 },
          { name: 'Expensive', variablesReference: 32, expensive: true, line: 1, column: 1, endLine: 2, endColumn: 1 },
          { name: 'Inner', variablesReference: 33, line: 1, column: 1, endLine: 4, endColumn: 1 },
          { name: 'Unrelated', variablesReference: 34, line: 5, column: 1, endLine: 10, endColumn: 1 },
        ] : [{ name: 'Locals', variablesReference: 31 }] });
        case 'variables':
          if (configuration.values) {
            const variables = configuration.values[args.variablesReference];
            return variables ? reply({ variables }) : send({ type: 'response', request_seq: request.seq,
              command, success: false, message: 'No such values' });
          }
          if (configuration.inlineScopes) controls.push({ command, ...args });
          if (configuration.nested) {
            controls.push({ command, ...args });
            const row = (name, value, variablesReference = 0) => ({ name, value, variablesReference });
            return reply({ variables: { 31: [row('hello', 'world'), row('x', '{…}', 41), row('twin', '1'), row('twin', '2')],
              41: [row('prop', '{…}', 42)], 42: [row('deep', '7')] }[args.variablesReference] });
          }
          return reply({ variables: [{ name: 'owner', variablesReference: 0,
            value: args.variablesReference === 33 ? 'Inner' : threads.get(selected) }] });
        case 'completions': {
          controls.push({ command, ...args, seq: request.seq });
          if (args.text === 'wait') {
            pendingCompletions = () => reply({ targets: [{ label: 'stale' }] });
            return output('Completion pending');
          }
          return reply({ targets: configuration.completions ?? [{ label: 'owner' }] });
        }
        case 'cancel':
          controls.push({ command, ...args });
          reply();
          if (configuration.inline) return output('Evaluation cancelled');
          return output(pendingHover ? 'Hover cancelled' : 'Completion cancelled');
        case 'evaluate':
          if (args.context === 'hover' || (configuration.inline && args.context === 'watch')) {
            controls.push({ command, ...args, seq: request.seq });
            if (args.expression === 'wait') {
              pendingHover = () => reply({ result: 'stale' });
              return output(args.context === 'hover' ? 'Hover pending' : 'Evaluation pending');
            }
            if (args.expression === 'missing') return send({
              type: 'response', request_seq: request.seq, command, success: false, message: 'Unknown symbol',
            });
            return reply({ result: configuration.value ?? threads.get(selected), type: 'string', variablesReference: 0, ...configuration.answer });
          }
          if (configuration.console && args.context === 'repl') controls.push({ command, ...args });
          if (args.expression in (configuration.answers ?? {})) {
            const body = configuration.answers[args.expression];
            return body ? reply(body) : send({ type: 'response', request_seq: request.seq, command,
              success: false, message: 'Unknown symbol' });
          }
          return reply({ result: threads.get(selected) ?? 'global', variablesReference: 0 });
        case 'pause':
          controls.push({ command, ...args });
          reply();
          return emit('stopped', { reason: 'pause', threadId: args.threadId });
        case 'source': return reply({ content: 'demo' });
        case 'setBreakpoints': {
          controls.push({ command, ...args });
          const points = args.breakpoints;
          const bindings = points.map(({ line }) => ({
            line, verified: line !== configuration.unverifiedLine,
            message: line === configuration.unverifiedLine ? 'No instructions here' : undefined,
          }));
          if (configuration.cursorEvents) {
            cursorLine = points.at(-1)?.line ?? cursorLine;
            output('Breakpoints: ' + points.map(row => row.line).join(','));
          }
          if (configuration.delayBind && points.length && !pendingBind) {
            pendingBind = () => reply({ breakpoints: bindings });
            return output('Binding pending');
          }
          return reply({ breakpoints: bindings });
        }
        case 'gotoTargets':
          controls.push({ command, ...args });
          return reply({ targets: configuration.destinations || [
            { id: 10, label: 'First statement', line: args.line, column: args.column },
            { id: 0, label: 'Second statement', line: args.line, column: args.column + 1 },
          ] });
        case 'goto':
          controls.push({ command, ...args });
          if (configuration.rejectJump) return send({
            type: 'response', request_seq: request.seq, command, success: false, message: 'Jump rejected',
          });
          if (configuration.cursorEvents) {
            output('Jumped to target ' + args.targetId);
            emit('stopped', { reason: 'goto', threadId: args.threadId });
          }
          return reply({});
        case 'stepInTargets': {
          controls.push({ command, ...args });
          const targets = configuration.targets || [
            { id: 21, label: 'parse()', line: 12, column: 4 },
            { id: 0, label: 'read()', line: 12, column: 10 },
          ];
          if (configuration.delayTargets && !pendingTargets) {
            pendingTargets = () => reply({ targets });
            return output('Targets pending');
          }
          return reply({ targets });
        }
        case 'stepBack': case 'reverseContinue':
        case 'restartFrame':
        case 'stepIn': case 'next': case 'stepOut': case 'continue':
          controls.push({ command, ...args });
          if (command === 'stepBack' && configuration.rejectReverse) return send({
            type: 'response', request_seq: request.seq, command, success: false, message: 'No execution history',
          });
          if (command === 'stepBack' && configuration.reverseEvents) {
            output('Stepped back on ' + args.threadId);
            emit('stopped', { reason: 'step', threadId: args.threadId });
            return reply();
          }
          if (command === 'continue' && configuration.rejectContinue) return send({
            type: 'response', request_seq: request.seq, command, success: false, message: 'Continue rejected',
          });
          if (command === 'continue' && configuration.cursorEvents) {
            emit('stopped', { reason: 'cursor', threadId: args.threadId });
            return reply({});
          }
          if (command === 'restartFrame' && configuration.rejectRestart) return send({
            type: 'response', request_seq: request.seq, command, success: false, message: 'Cannot restart native frame',
          });
          if (configuration.frameEvents && (command === 'restartFrame' || args.targetId != null)) {
            const restart = command === 'restartFrame';
            const threadId = restart ? selected : args.threadId;
            output(restart ? 'Restarted frame ' + args.frameId : 'Stepped into target ' + args.targetId);
            reply();
            return emit('stopped', { reason: restart ? 'restart' : 'step', threadId });
          }
          if (configuration.delayResume) {
            pendingResume = () => reply({ allThreadsContinued: true });
            return output('Resume pending');
          }
          return reply(['continue', 'reverseContinue'].includes(command) ? { allThreadsContinued: !args.singleThread && !configuration.partial } : {});
        case 'inspect': return reply({ controls });
        case 'event':
          if (args.event === 'thread') {
            if (args.body.reason === 'started') threads.set(args.body.threadId, args.body.name);
            else threads.delete(args.body.threadId);
          }
          emit(args.event, args.body);
          return reply();
        case 'delayList': pendingList = true; return reply();
        case 'flush':
          if (typeof pendingList === 'function') { pendingList(); pendingList = undefined; }
          pendingStack?.();
          pendingTargets?.();
          pendingBind?.();
          pendingCompletions?.();
          pendingHover?.();
          pendingHover = undefined;
          pendingResume?.();
          reply();
          return output('Requests flushed');
        default: return reply({});
      }
    },
  });
}

exports.activate = context => {
  const focus = [];
  const selector = { scheme: 'file', pattern: '**/*.demo' };
  const hover = vscode.languages.registerEvaluatableExpressionProvider(selector, {
    provideEvaluatableExpression(doc, pos, token) {
      const range = doc.getWordRangeAtPosition(pos);
      if (!range) return;
      const name = doc.getText(range);
      if (name === 'skip') return;
      if (name === 'slow') {
        debug.activeDebugConsole.appendLine('Provider pending');
        return new Promise(resolve => token.onCancellationRequested(() => {
          debug.activeDebugConsole.appendLine('Provider cancelled');
          resolve(new vscode.EvaluatableExpression(range, 'stale'));
        }));
      }
      if (name === 'wrong') return new vscode.EvaluatableExpression(new vscode.Range(0, 0, 0, 1), 'wrong');
      return new vscode.EvaluatableExpression(range, name === 'alias' ? 'owner' : undefined);
    },
  });
  const serialize = item => item ? {
    session: item.session.name, thread: item.threadId, frame: item.frameId,
    kind: item instanceof vscode.DebugStackFrame ? 'frame' : item instanceof vscode.DebugThread ? 'thread' : 'unknown',
  } : null;
  context.subscriptions.push(
    hover,
    commands.registerCommand('threaded.dropHover', () => hover.dispose()),
    vscode.languages.registerHoverProvider(selector, { provideHover: () => new vscode.Hover('Language docs') }),
    debug.registerDebugAdapterDescriptorFactory('threaded', { createDebugAdapterDescriptor }),
    debug.registerDebugConfigurationProvider('threaded', {
      provideDebugConfigurations: folder => [{ name: 'Found in ' + folder.name, type: 'threaded', request: 'launch' }],
    }, vscode.DebugConfigurationProviderTriggerKind.Dynamic),
    debug.registerDebugConfigurationProvider('older', {
      resolveDebugConfiguration: (_, config) => ({ ...config, type: 'threaded', isOlder: true }),
    }),
    debug.registerDebugConfigurationProvider('threaded', {
      resolveDebugConfiguration: (_, config) => config.isOlder ? { ...config, name: config.name + ', resolved' } : config,
    }),
    debug.onDidChangeActiveStackItem(item => focus.push(serialize(item))),
    commands.registerCommand('threaded.event', (event, body) => debug.activeDebugSession.customRequest('event', { event, body })),
    commands.registerCommand('threaded.flush', () => debug.activeDebugSession.customRequest('flush')),
    commands.registerCommand('threaded.delayList', () => debug.activeDebugSession.customRequest('delayList')),
    commands.registerCommand('threaded.frameCommand', async name => {
      const id = 'workbench.action.debug.' + name;
      if (!(await commands.getCommands()).includes(id)) throw new Error('Missing command ' + id);
      await commands.executeCommand(id);
    }),
    commands.registerCommand('threaded.cursorCommand', async id => {
      if (!(await commands.getCommands()).includes(id)) throw new Error('Missing command ' + id);
      await commands.executeCommand(id);
    }),
    commands.registerCommand('threaded.points', () => window.showInformationMessage(JSON.stringify(
      debug.breakpoints.map(point => [point.location.range.start.line, point.condition ?? null])))),
    commands.registerCommand('threaded.stoppedControls', () =>
      window.showInformationMessage(JSON.stringify(stoppedControls))),
    commands.registerCommand('threaded.inspect', async () => {
      const { controls } = await debug.activeDebugSession.customRequest('inspect');
      return window.showInformationMessage(JSON.stringify({ controls, focus, active: serialize(debug.activeStackItem) }));
    }),
  );
};
