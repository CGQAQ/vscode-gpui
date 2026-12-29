const vscode = require('vscode');

// Reports each request as "name: request {arguments}", in the order in which
// all programs got them. The configuration has the capabilities.
const seen = [];
let live = 0;
function adapter({ configuration, name }) {
  const emitter = new vscode.EventEmitter();
  let seq = 0, threads = [{ id: 1, name: 'main' }, { id: 2, name: 'worker' }];
  live++;
  const send = message => emitter.fire({ seq: ++seq, ...message });
  const event = (name, body) => send({ type: 'event', event: name, body });
  const stop = threadId => event('stopped', { reason: 'entry', threadId, ...configuration.stopped });
  return {
    onDidSendMessage: emitter.event,
    handleMessage(message) {
      const { command, arguments: args } = message;
      const respond = body => send({ type: 'response', request_seq: message.seq, command, success: true, body });
      if (['disconnect', 'terminate', 'restart', 'terminateThreads', 'launch', 'attach', 'setBreakpoints'].includes(command)) {
        const { restart, terminateDebuggee, suspendDebuggee, threadIds, arguments: again, breakpoints } = args;
        const lines = args.lines ?? breakpoints?.map(bp => bp.line);
        const cell = args.source?.path?.startsWith('vscode-notebook-cell:') ? args.source.path : undefined;
        seen.push([name + ' ' + command, { restart, terminateDebuggee, suspendDebuggee, threadIds,
          value: again?.value ?? args.value, data: again?.__restart ?? args.__restart, lines, cell, modified: args.sourceModified || undefined }]);
      }
      switch (command) {
        case 'initialize':
          if (configuration.fails && live > 1 && seen.length > configuration.fails) {
            return send({ type: 'response', request_seq: message.seq, command, success: false, message: 'Broken' });
          }
          respond({ supportsConfigurationDoneRequest: true, ...configuration.can });
          return configuration.late || event('initialized');
        case 'breakpointLocations': return respond({ breakpoints: [{ line: args.line, column: 3 }] });
        case 'launch':
        case 'attach':
          respond({});
          if (configuration.late) setTimeout(() => event('initialized'), configuration.late);
          return configuration.stops && stop(1);
        case 'threads': return respond({ threads });
        case 'stackTrace':
          return respond({ stackFrames: configuration.frames ?? [{ id: 1, name: 'main', line: 1, column: 1, source: { path: configuration.program } }] });
        // `lists` has what is inside of a number: names, or how many numbers.
        case 'scopes': return respond({ scopes: Object.keys(configuration.scopes ?? {}).map(name => ({ name, ...configuration.scopes[name] })) });
        case 'variables': {
          const { variablesReference, ...range } = args, list = configuration.lists[variablesReference];
          seen.push(['variables ' + variablesReference, range]);
          if (typeof list === 'string') return send({ type: 'response', request_seq: message.seq, command, success: false, message: list });
          const rows = list.names?.map(name => ({ name, value: name, variablesReference: 0, ...list.of?.[name] })) ?? [];
          const count = args.count ?? list.count ?? 0, first = args.start ?? 0;
          if (args.filter === 'named') return respond({ variables: rows });
          const numbers = Array.from({ length: count }, (_, at) => ({ name: String(first + at), value: String(first + at), variablesReference: 0 }));
          return respond({ variables: args.filter ? numbers : [...rows, ...numbers] });
        }
        case 'locations': return respond(configuration.places[args.locationReference]);
        // The program has gone on, and its values are others.
        case 'become':
          respond({});
          Object.assign(configuration, args);
          return stop(1);
        case 'setVariable':
          seen.push(['set', args]);
          return respond({ value: args.value });
        case 'setBreakpoints': return respond({ breakpoints: args.breakpoints.map((bp, id) => ({ id, verified: true, ...bp, ...configuration.moves?.[bp.line] })) });
        case 'restart':
          respond({});
          return stop(1);
        // It cleans up first, or it never ends by itself.
        case 'terminate':
          if (configuration.refuses) return send({ type: 'response', request_seq: message.seq, command, success: false, message: 'Not now' });
          respond({});
          event('output', { output: name + ' cleans up' });
          return configuration.stays || setTimeout(() => event('terminated'), configuration.takes ?? 0);
        case 'terminateThreads':
          respond({});
          threads = threads.filter(({ id }) => !args.threadIds.includes(id));
          return args.threadIds.forEach(threadId => event('thread', { reason: 'exited', threadId }));
        // The program is gone, and the adapter can want a new session with its data.
        case 'end':
          respond({});
          return event('terminated', args);
        case 'cancel':
          seen.push(['cancel', args]);
          return respond({});
        case 'say':
          respond({});
          return event(args.event, args.body);
        // The rest is for the console.
        case 'print':
          respond({});
          return args.forEach(body => event('output', body));
        case 'evaluate':
          if (configuration.unknown?.includes(args.expression)) {
            return send({ type: 'response', request_seq: message.seq, command, success: false, message: 'Unknown name' });
          }
          return respond({ result: configuration.answers?.[args.context] ?? args.expression, variablesReference: 0, ...configuration.inside?.[args.expression] });
        case 'completions': return respond({ targets: configuration.completions });
        case 'disconnect': return respond({});
        default: return respond({});
      }
    },
    dispose() { live--; },
  };
}

exports.activate = context => {
  const show = value => vscode.window.showInformationMessage(JSON.stringify(value));
  context.subscriptions.push(
    vscode.debug.registerDebugAdapterDescriptorFactory('session', {
      createDebugAdapterDescriptor: session => new vscode.DebugAdapterInlineImplementation(adapter(session)),
    }),
    vscode.languages.registerHoverProvider({ pattern: '**/words.txt' }, {
      provideHover: (doc, at) => new vscode.Hover('The word ' + doc.getText(doc.getWordRangeAtPosition(at))),
    }),
    vscode.commands.registerCommand('session.seen', () => show({ seen: seen.splice(0), live })),
    vscode.commands.registerCommand('session.end', body => { vscode.debug.activeDebugSession.customRequest('end', body); }),
    vscode.commands.registerCommand('session.become', values => { vscode.debug.activeDebugSession.customRequest('become', values); }),
    vscode.commands.registerCommand('session.say', (event, body) => { vscode.debug.activeDebugSession.customRequest('say', { event, body }); }),
    vscode.commands.registerCommand('session.print', (...bodies) => vscode.debug.activeDebugSession.customRequest('print', bodies)),
    vscode.commands.registerCommand('session.test', config => {
      const tests = vscode.tests.createTestController('session', 'Session');
      const item = tests.createTestItem('one', 'One');
      tests.items.add(item);
      let last;
      const debug = async request => {
        const run = tests.createTestRun(request, 'Debugged');
        run.started(item);
        run.token.onCancellationRequested(() => {
          show('cancelled');
          if (!config.patient) run.end();
        });
        last = run;
        await vscode.debug.startDebugging(vscode.workspace.workspaceFolders[0], config, { testRun: run });
      };
      const profile = tests.createRunProfile('Debug', vscode.TestRunProfileKind.Debug, debug, true);
      context.subscriptions.push(tests, vscode.commands.registerCommand('session.endTest', () => { last.end(); }));
      return debug(new vscode.TestRunRequest([item], undefined, profile));
    }),
    vscode.commands.registerCommand('session.start', (config, options) =>
      vscode.debug.startDebugging(vscode.workspace.workspaceFolders[0], config, options).then(ok => show({ ok }))),
  );
};
