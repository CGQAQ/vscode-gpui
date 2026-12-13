const v = require('vscode');
const scan = 'gpui_scan_markers';

const tool = {
  invoke({ input }) {
    const counts = { TODO: 0, FIXME: 0 };
    let line = input.firstLine;
    for (const match of input.text.matchAll(/\r\n?|\n|\b(?:TODO|FIXME)\b/g)) {
      const marker = match[0];
      if (marker === 'TODO' || marker === 'FIXME') {
        counts[marker]++;
        counts.first ??= line;
      } else {
        line++;
      }
    }
    return new v.LanguageModelToolResult([new v.LanguageModelTextPart(JSON.stringify(counts))]);
  },
};

// This example uses a fixed two-turn protocol and no external model.
const provider = {
  provideLanguageModelChatInformation() {
    return [{
      id: 'markers', name: 'Marker Summary', family: 'offline', version: '1',
      maxInputTokens: 70000, maxOutputTokens: 35000, capabilities: { toolCalling: true },
    }];
  },
  async provideTokenCount(_, value) {
    // One token per UTF-16 code unit for this model.
    return typeof value === 'string' ? value.length : JSON.stringify(value.content).length;
  },
  async provideLanguageModelChatResponse(_, messages, options, progress, token) {
    if (token.isCancellationRequested) return;
    const part = messages.at(-1)?.content[0];
    if (part instanceof v.LanguageModelTextPart && options.tools?.some(t => t.name === scan)) {
      progress.report(new v.LanguageModelToolCallPart('scan', scan, {
        text: part.value, firstLine: options.modelOptions?.firstLine ?? 1,
      }));
      return;
    }
    const call = messages.at(-2)?.content[0];
    if (!(part instanceof v.LanguageModelToolResultPart) ||
        !(call instanceof v.LanguageModelToolCallPart) || call.name !== scan || call.callId !== part.callId) {
      throw new Error('Expected a marker scan or its matching tool result.');
    }
    const { TODO, FIXME, first } = JSON.parse(part.content[0].value);
    const emit = text => progress.report(new v.LanguageModelTextPart(text));
    if (!first) return emit('No TODO or FIXME markers found.');
    emit(TODO + (TODO === 1 ? ' TODO' : ' TODOs'));
    emit(' and ' + FIXME + (FIXME === 1 ? ' FIXME.' : ' FIXMEs.'));
    emit(' First marker on line ' + first + '.');
  },
};

exports.activate = context => {
  context.subscriptions.push(
    v.lm.registerLanguageModelChatProvider('gpui-offline', provider),
    v.lm.registerTool(scan, tool),
  );
};
