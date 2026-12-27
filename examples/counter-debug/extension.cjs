const vscode = require('vscode');

exports.activate = context => {
  const { debug, commands, window } = vscode;
  const status = window.createStatusBarItem();
  context.subscriptions.push(
    status,
    vscode.languages.registerInlineValuesProvider({ scheme: 'file', pattern: '**/*.counter' }, {
      provideInlineValues(document, range, frame) {
        const line = frame.stoppedLocation.start.line;
        if (line >= document.lineCount || line < range.start.line || line > range.end.line) return [];
        return [new vscode.InlineValueVariableLookup(document.lineAt(line).range, 'count', true)];
      },
    }),
    vscode.languages.registerEvaluatableExpressionProvider({ scheme: 'file', pattern: '**/*.counter' }, {
      provideEvaluatableExpression(document, position) {
        const range = document.getWordRangeAtPosition(position);
        if (range && ['add', 'sub', 'print'].includes(document.getText(range))) {
          return new vscode.EvaluatableExpression(range, 'count');
        }
      },
    }),
    debug.registerDebugConfigurationProvider('counter', {
      resolveDebugConfiguration(_folder, config) {
        // Without a launch.json the open file starts.
        const { languageId, fileName } = window.activeTextEditor?.document ?? {};
        if (!config.type && !config.request && !config.name && languageId === 'counter') {
          config = { type: 'counter', name: 'Debug active counter', request: 'launch', program: fileName, stopOnEntry: true };
        }
        return { ...config, initialValue: config.initialValue ?? 0 };
      },
      resolveDebugConfigurationWithSubstitutedVariables(_folder, config) {
        if (!config.program?.endsWith('.counter')) throw new Error('Select a .counter program');
        return config;
      },
    }),
    debug.registerDebugAdapterDescriptorFactory('counter', {
      createDebugAdapterDescriptor(_session, executable) { return executable; },
    }),
    debug.onDidStartDebugSession(session => {
      if (session.type === 'counter') debug.activeDebugConsole.appendLine('Counter started');
    }),
    debug.onDidChangeActiveDebugSession(session => {
      if (session?.type === 'counter') { status.text = session.name; status.show(); }
      else status.hide();
    }),
    debug.onDidTerminateDebugSession(session => {
      if (session.type === 'counter') debug.activeDebugConsole.appendLine('Counter ended');
    }),
    debug.onDidReceiveDebugSessionCustomEvent(e => {
      if (e.event === 'counterOutput') debug.activeDebugConsole.appendLine('Counter printed ' + e.body.value);
    }),
    commands.registerCommand('counter.start', () => {
      const program = window.activeTextEditor?.document.fileName;
      return debug.startDebugging(undefined, {
        type: 'counter', name: 'Debug active counter', request: 'launch', program, stopOnEntry: true,
      });
    }),
    commands.registerCommand('counter.inspect', async () => {
      const session = debug.activeDebugSession;
      const value = session && await session.customRequest('counter');
      return window.showInformationMessage(JSON.stringify({
        name: session?.name, value: value?.count, breakpoints: debug.breakpoints.length,
        frame: debug.activeStackItem?.frameId,
      }));
    }),
  );
};
