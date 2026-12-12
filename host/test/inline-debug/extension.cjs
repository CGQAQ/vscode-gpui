const vscode = require('vscode');
const { debug, commands, window } = vscode;

// Emits initialized early, then defers the launch response until configurationDone.
function adapter() {
  const emitter = new vscode.EventEmitter();
  let seq = 0, launch, delayedWatch, value = 'original';
  const send = message => emitter.fire({ seq: ++seq, ...message });
  const respond = (request, body) => send({
    type: 'response', request_seq: request.seq, command: request.command, success: true, body,
  });
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: emitter.event,
    handleMessage(message) {
      switch (message.command) {
        case 'initialize':
          send({ type: 'event', event: 'initialized' });
          return respond(message, { supportsConfigurationDoneRequest: true, supportsSetExpression: true });
        case 'launch':
          launch = message;
          return;
        case 'setBreakpoints':
          return respond(message, { breakpoints: message.arguments.breakpoints.map(bp => ({ ...bp, verified: true })) });
        case 'configurationDone':
          respond(message, {});
          respond(launch, {});
          if (launch.arguments.watchFrames) return send({ type: 'event', event: 'stopped', body: { reason: 'step', threadId: 1 } });
          if (launch.arguments.terminateImmediately) return send({ type: 'event', event: 'terminated' });
          return send({ type: 'event', event: 'output', body: { output: launch.arguments.program } });
        case 'stackTrace':
          return respond(message, { stackFrames: [0, 1].map(id => ({ id, name: 'Frame ' + id, line: 1, column: 1 })) });
        case 'scopes':
          return respond(message, { scopes: [{ name: 'Locals', variablesReference: 1 }] });
        case 'variables':
          return respond(message, { variables: [
            { name: 'x', evaluateName: 'obj.x', value, variablesReference: 0 },
            { name: 'constant', evaluateName: 'obj.constant', value: '1', presentationHint: { attributes: ['readOnly'] } },
            { name: 'metadata', value: 'other' },
          ] });
        case 'evaluate':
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
  context.subscriptions.push(
    debug.registerDebugConfigurationProvider('inline', {
      resolveDebugConfiguration(folder, config) {
        return { ...config, rawScope: folder?.name ?? null, unresolved: config.program?.includes('${') };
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
    debug.registerDebugAdapterDescriptorFactory('inline', { createDebugAdapterDescriptor: adapter }),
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
