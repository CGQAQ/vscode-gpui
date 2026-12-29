// A debugger that fails in all the ways that Code - OSS tells apart. The configuration says which.
const vscode = require('vscode');
const { commands, debug, window } = vscode;

function adapter({ configuration }) {
  const emitter = new vscode.EventEmitter();
  let seq = 0;
  const send = message => emitter.fire({ seq: ++seq, ...message });
  const answer = ({ seq, command }, { message, error, ...body } = {}) => send({
    type: 'response', request_seq: seq, command, success: !message, message, body: error ? { error } : body,
  });
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: emitter.event,
    handleMessage(message) {
      if (message.type !== 'request') return;
      const { command } = message;
      if (command === 'launch' && configuration.says) send({ type: 'event', event: 'output', body: { output: configuration.says } });
      answer(message, configuration.fails?.[command] ?? (command === 'threads' ? { threads: [{ id: 1, name: 'main' }] } : {}));
      if (command === 'launch') send({ type: 'event', event: 'initialized' });
    },
    dispose: () => emitter.dispose(),
  });
}

exports.activate = ({ subscriptions }) => {
  const gives = step => (_folder, config) => {
    if (config[step] === 'error') throw new Error('No program in ' + config.name);
    return config[step] === 'null' ? null : config[step] === 'nothing' ? undefined : config;
  };
  subscriptions.push(
    debug.registerDebugAdapterDescriptorFactory('picky', { createDebugAdapterDescriptor: adapter }),
    debug.registerDebugConfigurationProvider('picky', {
      resolveDebugConfiguration: gives('first'), resolveDebugConfigurationWithSubstitutedVariables: gives('last'),
    }),
    commands.registerCommand('picky.start', async name => {
      const folder = vscode.workspace.workspaceFolders[0];
      const say = value => window.showInformationMessage(JSON.stringify(value));
      say(await debug.startDebugging(folder, name).then(started => ({ started }), ({ message }) => ({ message })));
    }),
    commands.registerCommand('picky.help', topic => { window.showInformationMessage(JSON.stringify({ topic })); }),
  );
};
