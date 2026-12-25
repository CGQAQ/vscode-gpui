const { debug, DebugAdapterInlineImplementation, EventEmitter } = require('vscode');
exports.activate = context => {
  for (const type of ['hidden', 'disabled']) {
    context.subscriptions.push(debug.registerDebugAdapterDescriptorFactory(type, { createDebugAdapterDescriptor() {
      const sent = new EventEmitter();
      return new DebugAdapterInlineImplementation({
        onDidSendMessage: sent.event, dispose() {},
        handleMessage({ seq, command }) {
          sent.fire({ type: 'response', seq: 1, request_seq: seq, command, success: true, body: {} });
          if (command === 'initialize') sent.fire({ type: 'event', seq: 2, event: 'initialized' });
        },
      });
    } }));
  }
};
