const v = require('vscode');

exports.activate = context => {
  context.subscriptions.push(
    v.lm.registerLanguageModelChatProvider('gpui-test', {
      provideLanguageModelChatInformation() {
        return [{ id: 'model', name: 'Test', capabilities: { toolCalling: true }, requiresAuthorization: true }];
      },
      provideLanguageModelChatResponse(_info, messages, _options, progress) {
        progress.report(new v.LanguageModelToolCallPart('test', 'gpui_echo', { text: messages[0].content[0].value }));
      },
    }),
    v.lm.registerTool('gpui_echo', {
      prepareInvocation() {
        return { confirmationMessages: { title: 'Run the test tool?', message: 'Echo text locally.' } };
      },
      invoke({ input }) {
        return new v.LanguageModelToolResult([new v.LanguageModelTextPart(input.text)]);
      },
    }),
  );
};
