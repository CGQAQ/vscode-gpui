const vscode = require('vscode');
const { commands, debug, window } = vscode;

// Independent thread stacks intentionally reuse references. Switches must
// reload scopes and ignore late replies even when every ID matches.
function createDebugAdapterDescriptor({ configuration }) {
  const emitter = new vscode.EventEmitter();
  let seq = 0, launch, selected, pendingStack, pendingList, pendingResume, pendingTargets;
  const controls = [];
  const threads = new Map([[0, 'Main'], [7, 'Worker']]);
  const send = msg => emitter.fire({ seq: ++seq, ...msg });
  const emit = (event, body) => send({ type: 'event', event, body });
  const output = text => emit('output', { output: text });
  const done = (req, body) => send({
    type: 'response', request_seq: req.seq, command: req.command, success: true, body,
  });
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: emitter.event,
    dispose: () => emitter.dispose(),
    handleMessage(request) {
      const { command, arguments: args } = request;
      const reply = body => done(request, body);
      switch (command) {
        case 'initialize':
          emit('initialized');
          return reply({ supportsConfigurationDoneRequest: true,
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
            id: n, name: threads.get(id) + ' frame ' + n, line: 1, column: 1,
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
        case 'scopes': return reply({ scopes: [{ name: 'Locals', variablesReference: 31 }] });
        case 'variables': return reply({ variables: [{ name: 'owner', value: threads.get(selected), variablesReference: 0 }] });
        case 'evaluate': return reply({ result: threads.get(selected), variablesReference: 0 });
        case 'pause':
          controls.push({ command, ...args });
          reply();
          return emit('stopped', { reason: 'pause', threadId: args.threadId });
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
        case 'restartFrame':
        case 'stepIn': case 'next': case 'stepOut': case 'continue':
          controls.push({ command, ...args });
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
          return reply(command === 'continue' ? { allThreadsContinued: !args.singleThread && !configuration.partial } : {});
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
  const serialize = item => item ? {
    session: item.session.name, thread: item.threadId, frame: item.frameId,
    kind: item instanceof vscode.DebugStackFrame ? 'frame' : item instanceof vscode.DebugThread ? 'thread' : 'unknown',
  } : null;
  context.subscriptions.push(
    debug.registerDebugAdapterDescriptorFactory('threaded', { createDebugAdapterDescriptor }),
    debug.onDidChangeActiveStackItem(item => focus.push(serialize(item))),
    commands.registerCommand('threaded.event', (event, body) => debug.activeDebugSession.customRequest('event', { event, body })),
    commands.registerCommand('threaded.flush', () => debug.activeDebugSession.customRequest('flush')),
    commands.registerCommand('threaded.delayList', () => debug.activeDebugSession.customRequest('delayList')),
    commands.registerCommand('threaded.frameCommand', async name => {
      const id = 'workbench.action.debug.' + name;
      if (!(await commands.getCommands()).includes(id)) throw new Error('Missing command ' + id);
      await commands.executeCommand(id);
    }),
    commands.registerCommand('threaded.inspect', async () => {
      const { controls } = await debug.activeDebugSession.customRequest('inspect');
      return window.showInformationMessage(JSON.stringify({ controls, focus, active: serialize(debug.activeStackItem) }));
    }),
  );
};
