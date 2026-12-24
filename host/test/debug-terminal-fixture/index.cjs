const vscode = require('vscode');
const path = require('node:path');

function adapter() {
  let next = 0, launch, sequence, capability;
  const emitter = new vscode.EventEmitter();
  const send = message => emitter.fire({ seq: ++next, ...message });
  const reply = (request, body) => send({
    type: 'response', command: request.command, request_seq: request.seq, success: true, body,
  });
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: emitter.event,
    handleMessage(message) {
      if (message.type === 'response') {
        vscode.window.showInformationMessage(JSON.stringify({
          capability, correlated: message.command === 'runInTerminal' && message.request_seq === sequence,
          succeeded: message.success, body: message.body, error: message.message,
        }));
        return reply(launch);
      }
      switch (message.command) {
        case 'initialize':
          capability = message.arguments.supportsRunInTerminalRequest &&
            message.arguments.supportsArgsCanBeInterpretedByShell === false;
          send({ type: 'event', event: 'initialized' });
          return reply(message, {});
        case 'launch': {
          launch = message;
          const params = {
            args: [process.execPath, path.join(__dirname, 'probe.cjs'), 'two words', '', '"$HOME";echo $(abc)', 'a\\b'],
            title: 'Fixture', cwd: '',
            env: { GPUI_DAP_LITERAL: '"value;$HOME"', TERM_PROGRAM: null },
          };
          switch (process.env.CODE_GPUI_TEST_DAP_CASE) {
            case 'external': params.kind = 'external'; break;
            case 'kind': params.kind = 'elsewhere'; break;
            case 'shell': params.argsCanBeInterpretedByShell = true; break;
            case 'invalid': params.env['INVALID=KEY'] = 'no'; break;
            case 'nul': params.args.push('no\0more'); break;
          }
          if (message.arguments.external) params.kind = 'external';
          sequence = next + 1;
          return send({ type: 'request', command: 'runInTerminal', arguments: params });
        }
        case 'threads': return reply(message, { threads: [] });
        default: return reply(message, {});
      }
    },
    dispose() { emitter.dispose(); },
  });
}
exports.activate = context => context.subscriptions.push(
  vscode.debug.registerDebugAdapterDescriptorFactory('terminalFixture', { createDebugAdapterDescriptor: adapter }),
  vscode.debug.registerDebugConfigurationProvider('terminalFixture', {
    provideDebugConfigurations() {
      return [
        { type: 'terminalFixture', name: 'Reviewed terminal', request: 'launch' },
        { type: 'terminalFixture', name: 'Terminal outside', request: 'launch', external: true },
      ];
    },
  }),
);
