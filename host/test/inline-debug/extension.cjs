const vscode = require('vscode');
const { debug, commands, window } = vscode;

// Emits initialized early, then defers the launch response until configurationDone.
const waiting = [];
function adapter({ configuration }) {
  if (configuration.exitOnInitialize) {
    return new vscode.DebugAdapterExecutable(process.execPath, ['-e', 'process.stdin.once("data", () => process.exit(23))']);
  }
  const emitter = new vscode.EventEmitter();
  const childRequests = new Map();
  let supportsChildren;
  const functionRequests = [], dataRequests = [], sourceRequests = [];
  const exceptionRequests = [], generatedRequests = [];
  let generatedPending, generatedLine;
  let delayedFilter, configured = false;
  const infoRequests = [], deferredInfo = [];
  let exception, heldContinue, delayedConsole;
  let delayedSource, delayedList, listRequests = 0;
  const runtime = { name: 'runtime.js', sourceReference: 51, origin: 'inline', adapterData: { version: 1 } };
  let seq = 0, launch, delayedWatch, delayedFunctions, value = 'original', sourceBindings = 0;
  const send = message => emitter.fire({ seq: ++seq, ...message });
  const respond = (request, body) => send({
    type: 'response', request_seq: request.seq, command: request.command, success: true, body,
  });
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: emitter.event,
    handleMessage(message) {
      if (message.type === 'response') {
        const original = childRequests.get(message.request_seq);
        if (original) {
          childRequests.delete(message.request_seq);
          respond(original, { success: message.success, message: message.message, supportsChildren });
        }
        return;
      }
      switch (message.command) {
        case 'openChild':
          childRequests.set(seq + 1, message);
          return send({ type: 'request', command: 'startDebugging', arguments: message.arguments });
        case 'initialize':
          supportsChildren = message.arguments.supportsStartDebuggingRequest;
          if (!configuration.failConfiguration) send({ type: 'event', event: 'initialized' });
          return respond(message, { supportsConfigurationDoneRequest: true, supportsSetExpression: true,
            supportsLoadedSourcesRequest: !!configuration.loadedSources, ...configuration.exceptionCaps });
        case 'launch':
          launch = message;
          if (configuration.failConfiguration) send({ type: 'event', event: 'initialized' });
          return;
        case 'launchDetails':
          return respond(message, { args: launch.arguments, sourceBindings,
            functionBindings: functionRequests.length, exceptions: exceptionRequests.length });
        case 'setExceptionBreakpoints': {
          const { filters, filterOptions } = message.arguments;
          exceptionRequests.push({ ...message.arguments, configured });
          const enabled = filterOptions ?? filters.map(filterId => ({ filterId }));
          if (configuration.exceptionCaps?.supportsConfigurationDoneRequest === false && !configured) {
            configured = true;
            respond(launch, {});
          }
          if (enabled.some(f => f.condition === 'reject') || configuration.rejectExceptions) {
            return send({ type: 'response', request_seq: message.seq, command: message.command,
              success: false, message: 'Invalid exception configuration' });
          }
          if (enabled.some(f => f.condition === 'pending')) {
            delayedFilter = message;
            return send({ type: 'event', event: 'output', body: { output: 'Waiting for filters' } });
          }
          respond(message, configuration.noVerification ? undefined : {
            breakpoints: enabled.map(({ condition }, i) => condition === 'bad'
              ? { id: i + 50, verified: false, message: 'Invalid exception condition' }
              : { id: i + 50, verified: true }),
          });
          if (delayedFilter) {
            respond(delayedFilter, { breakpoints: [{ verified: false, message: 'Old result' }] });
            delayedFilter = undefined;
          }
          return;
        }
        case 'exceptions':
          return respond(message, { requests: exceptionRequests, configured });
        case 'exceptionCaps':
          send({ type: 'event', event: 'capabilities', body: { capabilities: message.arguments } });
          return respond(message, {});
        case 'exceptionEvent':
          send({ type: 'event', event: 'breakpoint', body: message.arguments });
          return respond(message, {});
        case 'stopWithInfo':
          exception = message.arguments;
          send({ type: 'event', event: 'stopped', body: { reason: 'exception', ...exception.event } });
          return respond(message, {});
        case 'threads':
          return respond(message, { threads: [{ id: 17, name: 'main' }] });
        case 'exceptionInfo': {
          infoRequests.push(message.arguments);
          const { name = 'QueryError', delay, reject, empty } = exception ?? {};
          const answer = () => {
            if (reject) return send({ type: 'response', request_seq: message.seq, command: message.command,
              success: false, message: 'Exception data expired' });
            if (empty) return respond(message);
            respond(message, {
              exceptionId: name, breakMode: 'userUnhandled', description: 'Unable to load the selected record',
              details: {
                typeName: name, fullTypeName: 'app.' + name, evaluateName: '$exception',
                message: 'Request failed in ' + configuration.name, stackTrace: 'at load (query.ts:24)\nat run (main.ts:7)',
                innerException: [{ typeName: 'ConnectionError', message: 'Database unavailable',
                  stackTrace: 'at connect (db.ts:18)', innerException: [{ typeName: 'Timeout', message: 'Timed out after 5s' }] }],
              },
            });
          };
          if (delay) {
            deferredInfo.push(answer);
            return send({ type: 'event', event: 'output', body: { output: 'Exception details pending' } });
          }
          return answer();
        }
        case 'continue':
          if (configuration.generatedStop && generatedLine) {
            respond(message, {});
            return setImmediate(() => send({ type: 'event', event: 'stopped',
              body: { reason: 'breakpoint', threadId: 17, hitBreakpointIds: [401] } }));
          }
          if (!exception?.holdContinue) return respond(message, {});
          heldContinue = message;
          return send({ type: 'event', event: 'output', body: { output: 'Continue pending' } });
        case 'finishContinue':
          respond(heldContinue, {});
          heldContinue = undefined;
          return respond(message, {});
        case 'finishInfo':
          deferredInfo.splice(0).forEach(answer => answer());
          return respond(message, {});
        case 'infoBarrier':
          send({ type: 'event', event: 'output', body: { output: 'Exception requests drained' } });
          return respond(message, {});
        case 'infoRequests': return respond(message, { requests: infoRequests });
        case 'raiseException': {
          const filters = exceptionRequests.at(-1)?.filterOptions ?? [];
          if (filters.some(f => f.filterId === 'raised' && (!f.condition || f.condition === message.arguments.name))) {
            send({ type: 'event', event: 'stopped', body: { reason: 'exception', threadId: 1 } });
          }
          return respond(message, {});
        }
        case 'failLaunch':
          respond(message, {});
          return send({ type: 'response', request_seq: launch.seq, command: launch.command,
            success: false, message: 'Late rejection' });
        case 'enableData':
          send({ type: 'event', event: 'capabilities', body: { capabilities: { supportsDataBreakpoints: true } } });
          return respond(message, {});
        case 'dataBreakpointInfo':
          dataRequests.push(message.arguments);
          if (message.arguments.name === 'x') return respond(message, { dataId: 'transient', description: 'local x' });
          return respond(message, { dataId: null, description: 'Cannot bind constant' });
        case 'setDataBreakpoints':
          dataRequests.push(message.arguments.breakpoints);
          return respond(message, { breakpoints: message.arguments.breakpoints.map((_, id) => ({ id, verified: true })) });
        case 'data':
          return respond(message, { requests: dataRequests });
        case 'setFunctionBreakpoints':
          functionRequests.push(message.arguments.breakpoints);
          if (message.arguments.breakpoints.some(bp => bp.name === 'rejected')) {
            return send({ type: 'response', request_seq: message.seq, command: message.command,
              success: false, message: 'Invalid symbol' });
          }
          if (message.arguments.breakpoints.some(bp => bp.name === 'delayed')) {
            delayedFunctions = message;
            return send({ type: 'event', event: 'output', body: { output: 'Waiting for symbols' } });
          }
          respond(message, { breakpoints: message.arguments.breakpoints.map((_, id) => ({ id, verified: true })) });
          if (delayedFunctions) {
            respond(delayedFunctions, { breakpoints: delayedFunctions.arguments.breakpoints.map(() => ({ verified: false })) });
            delayedFunctions = undefined;
          }
          return;
        case 'functions':
          return respond(message, { requests: functionRequests });
        case 'enableFunctions':
          send({ type: 'event', event: 'capabilities', body: { capabilities: { supportsFunctionBreakpoints: true } } });
          return respond(message, {});
        case 'unbindFunction':
          send({ type: 'event', event: 'breakpoint', body: {
            reason: 'changed', breakpoint: { id: 0, verified: false, message: 'Symbol unloaded' },
          } });
          return respond(message, {});
        case 'generatedRequests':
          return respond(message, { requests: generatedRequests });
        case 'resolvedSource':
          send({ type: 'event', event: 'breakpoint', body: {
            reason: 'changed', breakpoint: { id: 401, verified: true, line: message.arguments.line },
          } });
          return respond(message, {});
        case 'setBreakpoints':
          sourceBindings++;
          if (message.arguments.source.sourceReference > 0) {
            generatedRequests.push(message.arguments);
            if (message.arguments.breakpoints[0]?.condition === 'delay') {
              generatedPending = message;
              return send({ type: 'event', event: 'output', body: { output: 'Binding generated source' } });
            }
            if (message.arguments.breakpoints[0]?.condition === 'reject') {
              return send({ type: 'response', request_seq: message.seq, command: message.command,
                success: false, message: 'Generated instructions unavailable' });
            }
            const breakpoints = message.arguments.breakpoints.map((bp, i) => ({
              ...bp, id: 401 + i, verified: true, line: configuration.moveGenerated || bp.line,
            }));
            generatedLine = breakpoints[0]?.line;
            respond(message, { breakpoints });
            if (generatedPending) {
              respond(generatedPending, { breakpoints: [{ verified: false, message: 'stale' }] });
              generatedPending = undefined;
            }
            return;
          }
          return respond(message, { breakpoints: message.arguments.breakpoints.map(bp => ({ ...bp, verified: true })) });
        case 'configurationDone':
          configured = true;
          if (configuration.failConfiguration) {
            return send({ type: 'response', request_seq: message.seq, command: message.command,
              success: false, message: 'Configuration failed' });
          }
          if (configuration.awaitChild) {
            respond(message, {});
            childRequests.set(seq + 1, launch);
            return send({ type: 'request', command: 'startDebugging', arguments: configuration.awaitChild });
          }
          if (configuration.holdLaunch) {
            respond(message, {});
            return send({ type: 'event', event: 'output', body: { output: 'Holding launch' } });
          }
          if (launch.arguments.waitForPeer) {
            // Neither launch may return before both adapters are configured.
            waiting.push(() => { respond(message, {}); respond(launch, {}); });
            if (waiting.length === 2) waiting.splice(0).forEach(finish => finish());
            return;
          }
          respond(message, {});
          respond(launch, {});
          if (launch.arguments.watchFrames) return send({ type: 'event', event: 'stopped', body: { reason: 'step', threadId: 1 } });
          if (launch.arguments.terminateImmediately) return send({ type: 'event', event: 'terminated' });
          return send({ type: 'event', event: 'output', body: { output: launch.arguments.program } });
        case 'stackTrace':
          if (configuration.virtualSources) return respond(message, { stackFrames: [
            { id: 0, name: 'runtime', line: configuration.generatedStop && generatedLine || 2, column: 7,
              source: { name: 'Generated', sourceReference: 41, adapterData: { revision: 7 } } },
            { id: 1, name: 'remote', line: 2, column: 2,
              source: { name: 'generated.py', path: configuration.program, sourceReference: 42 } },
            { id: 2, name: 'missing', line: 1, column: 1, source: { name: 'missing.ts', sourceReference: 43 } },
            { id: 3, name: 'delayed', line: 1, column: 1, source: { name: 'slow.js', sourceReference: 44 } },
            { id: 4, name: 'local', line: 1, column: 2, source: { path: configuration.program, sourceReference: 0 } },
            { id: 5, name: 'binary', line: 1, column: 1, source: { sourceReference: 45 } },
          ] });
          return respond(message, { stackFrames: [0, 1].map(id => ({ id, name: 'Frame ' + id, line: 1, column: 1 })) });
        case 'setLoadedCapability':
          send({ type: 'event', event: 'capabilities',
            body: { capabilities: { supportsLoadedSourcesRequest: message.arguments.enabled } } });
          return respond(message, {});
        case 'emitLoaded':
          send({ type: 'event', event: 'loadedSource',
            body: { reason: message.arguments.reason, source: message.arguments.source ?? runtime } });
          return respond(message, {});
        case 'loadedSources': {
          listRequests++;
          if (configuration.delayList && listRequests === 1) {
            delayedList = message;
            return send({ type: 'event', event: 'output', body: { output: 'Waiting for sources' } });
          }
          if (delayedList) {
            respond(delayedList, { sources: [{ name: 'stale.js', sourceReference: 91 }] });
            delayedList = undefined;
          }
          if (configuration.rejectList) return send({ type: 'response', request_seq: message.seq,
            command: message.command, success: false, message: 'Modules unavailable' });
          return respond(message, { sources: configuration.emptyList ? [] : [
            runtime, runtime, { path: configuration.program, sourceReference: 0 }, { path: 'unsafe-relative.js' },
            { name: 'bundle', sources: [
              { name: 'compiled.py', path: configuration.program, sourceReference: 42 },
              { name: 'missing.js', sourceReference: 43 }, { name: 'slow.js', sourceReference: 44 },
            ] },
            ...(configuration.scriptPaths ?? []).map((path, index) => ({ path, sourceReference: 100 + index })),
          ] });
        }
        case 'listRequests': return respond(message, { count: listRequests });
        case 'sources':
          return respond(message, { requests: sourceRequests });
        case 'source': {
          if (delayedSource) {
            respond(delayedSource, { content: 'Stale source' });
            delayedSource = undefined;
          }
          const { sourceReference } = message.arguments;
          sourceRequests.push(message.arguments);
          if (sourceReference === 43) {
            return send({ type: 'response', request_seq: message.seq, command: message.command,
              success: false, message: 'Generated module unloaded' });
          }
          if (sourceReference === 44) {
            delayedSource = message;
            return send({ type: 'event', event: 'output', body: { output: 'Waiting for source' } });
          }
          if (sourceReference === 45) return respond(message, { content: 'Not text\0' });
          if (sourceReference === 42) return respond(message, { content: '# Remote\nprint("hello")' });
          return respond(message, { mimeType: 'text/javascript; charset=utf-8',
            content: '// ' + configuration.name + '\n/*😀*/const answer = ' + sourceRequests.length + ';' });
        }
        case 'scopes':
          return respond(message, { scopes: [{ name: 'Locals', variablesReference: 1 }] });
        case 'variables':
          return respond(message, { variables: [
            { name: 'x', evaluateName: 'obj.x', value, variablesReference: 0 },
            { name: 'constant', evaluateName: 'obj.constant', value: '1', presentationHint: { attributes: ['readOnly'] } },
            { name: 'metadata', value: 'other' },
          ] });
        case 'consoleOutput':
          send({ type: 'event', event: 'output', body: { output: message.arguments.text } });
          if (delayedConsole) {
            respond(delayedConsole, { result: 'delayed answer', variablesReference: 0 });
            delayedConsole = undefined;
          }
          return respond(message, {});
        case 'evaluate':
          if (message.arguments.expression === 'delay-console') {
            delayedConsole = message;
            return send({ type: 'event', event: 'output', body: { output: 'Evaluation pending' } });
          }
          if (message.arguments.frameId === 0) { delayedWatch = message; return; }
          if (delayedWatch) {
            respond(delayedWatch, { result: 'stale', variablesReference: 0 });
            delayedWatch = undefined;
          }
          return respond(message, { result: message.arguments.context + ':' + value, variablesReference: 2 });
        case 'setExpression':
          value = [message.arguments.frameId, message.arguments.expression, message.arguments.value].join(':');
          return respond(message, { value });
        default: respond(message, {});
      }
    },
    dispose: () => emitter.dispose(),
  });
}

exports.activate = context => {
  let changed;
  let configurationProvider;
  const sessions = new Set();
  const factory = debug.registerDebugAdapterDescriptorFactory('inline', { createDebugAdapterDescriptor: adapter });
  context.subscriptions.push(
    debug.onDidStartDebugSession(session => sessions.add(session)),
    debug.onDidTerminateDebugSession(session => sessions.delete(session)),
    commands.registerCommand('inline.finishInfo', async (background = false) => {
      const session = background ? [...sessions].find(s => s !== debug.activeDebugSession) : debug.activeDebugSession;
      await session.customRequest('finishInfo');
      return session.customRequest('infoBarrier');
    }),
    commands.registerCommand('inline.infoRequests', async () => window.showInformationMessage(JSON.stringify(
      await debug.activeDebugSession.customRequest('infoRequests')))),
    commands.registerCommand('inline.exceptions', async () => window.showInformationMessage(JSON.stringify(
      await debug.activeDebugSession.customRequest('exceptions')))),
    commands.registerCommand('inline.loaded', (command, args) => debug.activeDebugSession.customRequest(command, args)),
    commands.registerCommand('inline.listRequests', async () =>
      window.showInformationMessage(JSON.stringify(await debug.activeDebugSession.customRequest('listRequests')))),
    commands.registerCommand('inline.readSource', async () => {
      const session = debug.activeDebugSession;
      const uri = debug.asDebugSourceUri({ path: session.configuration.program, sourceReference: 42 }, session);
      const doc = await vscode.workspace.openTextDocument(uri);
      return window.showInformationMessage(JSON.stringify({
        uri: doc.uri.toString(), text: doc.getText(), language: doc.languageId,
        active: window.activeTextEditor?.document.uri.toString(),
      }));
    }),
    commands.registerCommand('inline.generatedPoints', async (action, rawUri) => {
      const session = debug.activeDebugSession;
      if (action === 'add') {
        const uri = rawUri ? vscode.Uri.parse(rawUri) : window.activeTextEditor.document.uri;
        await debug.addBreakpoints([new vscode.SourceBreakpoint(new vscode.Location(uri, new vscode.Position(0, 3)))]);
      }
      if (action === 'remove') await debug.removeBreakpoints(debug.breakpoints.filter(p => p.location?.uri.scheme === 'debug'));
      const points = await Promise.all(debug.breakpoints.filter(p => p.location?.uri.scheme === 'debug').map(async bp => ({
        id: bp.id, uri: bp.location.uri.toString(), line: bp.location.range.start.line, condition: bp.condition,
        raw: session && await session.getDebugProtocolBreakpoint(bp),
      })));
      const calls = session ? await session.customRequest('generatedRequests') : { requests: [] };
      return window.showInformationMessage(JSON.stringify({ points, ...calls }));
    }),
    commands.registerCommand('inline.inspectSource', async () => {
      const editor = window.activeTextEditor;
      const session = debug.activeDebugSession;
      const { requests } = session ? await session.customRequest('sources') : { requests: [] };
      const last = requests.at(-1)?.source;
      const source = editor?.document.uri.scheme === 'debug' ? editor.document : undefined;
      return window.showInformationMessage(JSON.stringify({
        requests, expected: last && debug.asDebugSourceUri(last, session).toString(),
        open: vscode.workspace.textDocuments.filter(d => d.uri.scheme === 'debug').map(d => d.uri.toString()),
        active: source?.uri.toString(), text: source?.getText(), language: source?.languageId,
        save: source && await source.save(),
        edit: source && await editor.edit(edit => edit.insert(new vscode.Position(0, 0), 'unexpected')),
      }));
    }),
    commands.registerCommand('inline.requestChild', async args => {
      const result = await debug.activeDebugSession.customRequest('openChild', args);
      return window.showInformationMessage(JSON.stringify(result));
    }),
    commands.registerCommand('inline.parallelStart', async (...configs) => {
      const result = await Promise.all(configs.map(config =>
        debug.startDebugging(vscode.workspace.workspaceFolders[0], config)));
      return window.showInformationMessage(JSON.stringify(result));
    }),
    commands.registerCommand('inline.consoleOutput', (id, text) =>
      [...sessions].find(s => s.id === id).customRequest('consoleOutput', { text })),
    commands.registerCommand('inline.appendConsole', text => debug.activeDebugConsole.appendLine(text)),
    commands.registerCommand('inline.launchDetails', async () => window.showInformationMessage(JSON.stringify(
      await debug.activeDebugSession.customRequest('launchDetails')))),
    commands.registerCommand('inline.startChild', async (name, managed, merge, options, config) => {
      const started = await debug.startDebugging(vscode.workspace.workspaceFolders[0],
        { name, request: 'launch', type: 'inline', ...config },
        { parentSession: debug.activeDebugSession, lifecycleManagedByParent: managed,
          consoleMode: merge ? vscode.DebugConsoleMode.MergeWithParent : vscode.DebugConsoleMode.Separate, ...options });
      return window.showInformationMessage(JSON.stringify({ started }));
    }),
    commands.registerCommand('inline.inspectSessions', () => window.showInformationMessage(JSON.stringify(
      [...sessions].map(session => ({ id: session.id, name: session.name,
        parent: session.parentSession?.id, active: session === debug.activeDebugSession }))))),
    commands.registerCommand('inline.callDebugCommand', async (id, ...args) => {
      await commands.executeCommand(id, ...args);
      return window.showInformationMessage(JSON.stringify({ active: debug.activeDebugSession?.id }));
    }),
    commands.registerCommand('inline.stopSession', async id => {
      const session = [...sessions].find(s => s.id === id);
      if (session) await debug.stopDebugging(session);
    }),
    commands.registerCommand('inline.sessions', async () => {
      const [bp] = debug.breakpoints;
      const all = await Promise.all([...sessions].map(async session => ({
        name: session.name, active: session === debug.activeDebugSession, folder: session.workspaceFolder?.name,
        program: session.configuration.program, scope: session.configuration.resolvedScope,
        protocol: bp && await session.getDebugProtocolBreakpoint(bp),
        ...await session.customRequest('functions'),
      })));
      return window.showInformationMessage(JSON.stringify(all));
    }),
    commands.registerCommand('inline.stopBackground', () => debug.stopDebugging(
      [...sessions].find(session => session !== debug.activeDebugSession))),
    commands.registerCommand('inline.stopAll', () => debug.stopDebugging()),
    commands.registerCommand('inline.failLaunch', id =>
      (id ? [...sessions].find(s => s.id === id) : debug.activeDebugSession).customRequest('failLaunch')),
    commands.registerCommand('inline.rename', (id, name) => {
      const session = [...sessions].find(session => session.id === id);
      session.name = name;
    }),
    commands.registerCommand('inline.dropConfiguration', () => {
      configurationProvider.dispose();
      return window.showInformationMessage(JSON.stringify('configuration disposed'));
    }),
    configurationProvider = debug.registerDebugConfigurationProvider('inline', {
      resolveDebugConfiguration(folder, config) {
        return { ...config, rawScope: folder?.name ?? null, unresolved: config.program?.includes('${'),
          resolvedNoDebug: config.noDebug };
      },
      resolveDebugConfigurationWithSubstitutedVariables(folder, config) {
        return { ...config, resolvedScope: folder?.name ?? null, after: config.program };
      },
      provideDebugConfigurations(folder) {
        const uri = vscode.Uri.joinPath(folder.uri, 'test.js');
        debug.addBreakpoints([new vscode.SourceBreakpoint(new vscode.Location(uri, new vscode.Position(1, 0)))]);
        return [{ name: 'Initial configuration', type: 'inline', request: 'launch', program: '${file}' }];
      },
    }),
    factory,
    commands.registerCommand('inline.dropFactory', () => {
      factory.dispose();
      return window.showInformationMessage(JSON.stringify({ disposed: true }));
    }),
    debug.registerDebugAdapterTrackerFactory('inline', {
      createDebugAdapterTracker() {
        return { onWillStopSession() { debug.activeDebugConsole.appendLine('Tracker stopped'); } };
      },
    }),
    debug.onDidChangeBreakpoints(event => { if (event.changed.length) changed = event.changed[0]; }),
    commands.registerCommand('inline.startTaskLaunch', async () => {
      const started = await debug.startDebugging(vscode.workspace.workspaceFolders.at(-1), 'Launch');
      window.showInformationMessage(JSON.stringify({ started, active: !!debug.activeDebugSession }));
    }),
    commands.registerCommand('inline.startSecond', () =>
      debug.startDebugging(vscode.workspace.workspaceFolders[1], 'Launch')),
    commands.registerCommand('inline.scope', () => {
      const session = debug.activeDebugSession;
      return window.showInformationMessage(JSON.stringify({
        folder: session.workspaceFolder?.name ?? null, ...session.configuration,
      }));
    }),
    commands.registerCommand('inline.enableData', () => debug.activeDebugSession.customRequest('enableData')),
    commands.registerCommand('inline.removeData', () => debug.removeBreakpoints(debug.breakpoints.filter(bp => bp.dataId))),
    commands.registerCommand('inline.data', async () => {
      const session = debug.activeDebugSession;
      const points = debug.breakpoints.filter(bp => bp.dataId);
      return window.showInformationMessage(JSON.stringify({
        ...await session?.customRequest('data'),
        points: points.map(({ dataId, condition, hitCondition, enabled }) => ({ dataId, condition, hitCondition, enabled })),
        changed: !!changed && changed === points[0],
        protocol: session && points.length ? await session.getDebugProtocolBreakpoint(points[0]) : undefined,
      }));
    }),
    commands.registerCommand('inline.addFunctions', () => debug.addBreakpoints([
      new vscode.FunctionBreakpoint('entry'),
      new vscode.FunctionBreakpoint('conditional', true, 'ok'),
      new vscode.FunctionBreakpoint('counted', true, undefined, '3'),
      new vscode.FunctionBreakpoint('logged', true, undefined, undefined, 'log'),
    ])),
    commands.registerCommand('inline.removeFunctions', () =>
      debug.removeBreakpoints(debug.breakpoints.filter(bp => bp instanceof vscode.FunctionBreakpoint))),
    commands.registerCommand('inline.enableFunctions', () => debug.activeDebugSession.customRequest('enableFunctions')),
    commands.registerCommand('inline.unbindFunction', () => debug.activeDebugSession.customRequest('unbindFunction')),
    commands.registerCommand('inline.functions', async () => {
      const session = debug.activeDebugSession;
      const points = debug.breakpoints.filter(bp => bp instanceof vscode.FunctionBreakpoint);
      return window.showInformationMessage(JSON.stringify({
        ...await session.customRequest('functions'), names: points.map(bp => bp.functionName),
        changed: !!changed && changed === points[0],
        protocol: points.length ? await session.getDebugProtocolBreakpoint(points[0]) : undefined,
      }));
    }),
    commands.registerCommand('inline.changes', () => window.showInformationMessage(JSON.stringify({
      changed: changed === debug.breakpoints[0], logMessage: changed?.logMessage,
    }))),
    commands.registerCommand('inline.inspect', async () => {
      const [point] = debug.breakpoints;
      const bp = await debug.activeDebugSession.getDebugProtocolBreakpoint(point);
      debug.removeBreakpoints([point]);
      return window.showInformationMessage(JSON.stringify(bp));
    }),
  );
};
