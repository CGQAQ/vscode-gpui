const v = require('vscode');

async function countMarkers() {
  const editor = v.window.activeTextEditor;
  if (!editor) return v.window.showInformationMessage('Open a text file to count markers.');
  const range = editor.selection.isEmpty ? undefined : editor.selection;
  const text = editor.document.getText(range);
  const firstLine = (range?.start.line ?? 0) + 1;
  const [model] = await v.lm.selectChatModels({ vendor: 'gpui-offline', id: 'markers' });
  if (!model) return v.window.showWarningMessage('Load the Offline Marker Provider extension.');
  const tool = v.lm.tools.find(t => t.name === 'gpui_scan_markers');
  if (!tool) return v.window.showWarningMessage('Enable extension tools to count markers.');
  if (await model.countTokens(text) > 32768) {
    return v.window.showWarningMessage('Select a smaller region of up to 32,768 characters.');
  }

  const messages = [v.LanguageModelChatMessage.User(text)];
  const request = await model.sendRequest(messages, {
    tools: [tool], toolMode: v.LanguageModelChatToolMode.Required, modelOptions: { firstLine },
  });
  // Accept exactly one call to the read-only tool we offered.
  const parts = await Array.fromAsync(request.stream);
  const call = parts[0];
  if (parts.length !== 1 || !(call instanceof v.LanguageModelToolCallPart) || call.name !== tool.name) {
    throw new Error('The model did not request a single marker scan.');
  }
  const result = await v.lm.invokeTool(call.name, { input: call.input, toolInvocationToken: undefined });
  messages.push(
    v.LanguageModelChatMessage.Assistant([call]),
    v.LanguageModelChatMessage.User([new v.LanguageModelToolResultPart(call.callId, result.content)]),
  );
  const response = await model.sendRequest(messages);
  return v.window.showInformationMessage((await Array.fromAsync(response.text)).join(''));
}

exports.activate = context => {
  context.subscriptions.push(v.commands.registerCommand('gpui.countMarkers', () =>
    countMarkers().catch(error => v.window.showErrorMessage(error.message))));
};
