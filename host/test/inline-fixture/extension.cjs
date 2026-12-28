const {
  commands, languages, window, InlineCompletionItem, InlineCompletionList, InlineCompletionTriggerKind,
  InlineCompletionEndOfLifeReasonKind, InlineCompletionsDisposeReasonKind, PartialAcceptTriggerKind,
  Range, SnippetString, EventEmitter,
} = require('vscode');

const selector = { scheme: 'file', language: 'javascript', pattern: '**/inline.js' };
const report = value => window.showInformationMessage(JSON.stringify(value));
const item = (text, range, command) => new InlineCompletionItem(text, range, command);

exports.activate = context => {
  const changes = new EventEmitter();
  const models = new EventEmitter(), options = new EventEmitter();
  const modelInfo = {
    models: [{ id: 'first', name: 'First' }, { id: 'second', name: 'Second' }], currentModelId: 'first',
  };
  const providerOptions = [{
    id: 'length', label: 'Length', currentValueId: 'short',
    values: [{ id: 'short', label: 'Short' }, { id: 'long', label: 'Long' }],
  }];
  const stats = { shown: [], calls: [], ended: [], released: [], partial: [], accepted: 0, rejected: 0 };
  let pause = false;
  const provider = languages.registerInlineCompletionItemProvider(selector, {
    onDidChange: changes.event,
    modelInfo, onDidChangeModelInfo: models.event,
    providerOptions, onDidChangeProviderOptions: options.event,
    provideInlineCompletionItems(doc, position, info, token) {
      stats.calls.push(info.triggerKind === InlineCompletionTriggerKind.Automatic ? 'automatic' : 'explicit');
      if (pause) {
        pause = false;
        return new Promise(resolve => {
          token.onCancellationRequested(() => {
            report('cancelled');
            resolve(new InlineCompletionList([item('helLate')]));
          });
          report('waiting');
        });
      }
      const line = doc.lineAt(position.line).text;
      const before = line.slice(0, position.character);
      const selected = info.selectedCompletionInfo;
      if (selected) {
        const { start, end } = selected.range;
        stats.selected = [start.line, start.character, end.line, end.character, selected.text];
        const change = item('other', new Range(1, 0, 1, 5));
        change.isInlineEdit = true;
        return [item(selected.text + '(true)', selected.range), change];
      }
      const point = new Range(position, position);
      if (before === 'mode') return [item(' ' + modelInfo.currentModelId + ' ' + providerOptions[0].currentValueId, point)];
      if (before === 'many') return Array.from({ length: 50 }, (_, i) => item('many' + i));
      if (before.endsWith('snip')) return [item(new SnippetString('snippet(${1:value})$0'))];
      if (before.endsWith('multi')) return [item('multiple {\n  run();\n}')];
      if (before === 'punct') return [item('.  [🐈] tail', point)];
      if (before === '🐈bad') {
        return [
          item('badly', new Range(0, 1, 0, 5)), item('badly', new Range(0, 2, 1, 1)),
          item('badly', new Range(0, 2, 0, 6)), item('different'), item(''),
          item('bad\0'), item('bad\ud800'), item('a'.repeat(8193), point),
          item('line\n'.repeat(129), point), item('ly', point), item('ly', point),
        ];
      }
      if (line === 'hel!') return [item('hello!'), item('help?'), item('he!')];
      if (!before.endsWith('hel')) return [];
      const range = new Range(position.translate(0, -3), position);
      const command = { title: 'After insertion', command: 'test.afterInline', arguments: [range] };
      return new InlineCompletionList([item('helloWorld()', range, command), item('helpMe()')]);
    },
    handleDidShowCompletionItem(_item, text) { stats.shown.push(text); },
    handleDidPartiallyAcceptCompletionItem(item, value) {
      // The upstream adapter calls both the legacy and typed overloads.
      if (typeof value !== 'number') stats.partial.push([item.insertText, PartialAcceptTriggerKind[value.kind], value.acceptedLength]);
    },
    handleDidRejectCompletionItem() { stats.rejected++; },
    handleEndOfLifetime(_item, reason) { stats.ended.push(InlineCompletionEndOfLifeReasonKind[reason.kind]); },
    handleListEndOfLifetime(_list, reason) { stats.released.push(InlineCompletionsDisposeReasonKind[reason.kind]); },
  });
  context.subscriptions.push(
    changes, models, options, provider,
    commands.registerCommand('test.triggerInline', () => commands.executeCommand('editor.action.inlineSuggest.trigger')),
    commands.registerCommand('test.inlineLine', () => commands.executeCommand('editor.action.inlineSuggest.acceptNextLine')),
    commands.registerCommand('test.removeInline', () => provider.dispose()),
    commands.registerCommand('test.changeInline', () => changes.fire()),
    commands.registerCommand('test.changeInlineModel', () => {
      modelInfo.currentModelId = 'second';
      models.fire();
    }),
    commands.registerCommand('test.changeInlineOptions', () => {
      providerOptions[0].currentValueId = 'long';
      options.fire();
    }),
    commands.registerCommand('test.inlineStats', () => report(stats)),
    commands.registerCommand('test.pauseInline', () => {
      pause = true;
      return report('armed');
    }),
    commands.registerCommand('test.afterInline', range => {
      if (!(range instanceof Range)) throw new Error('Lost inline completion command argument');
      stats.accepted++;
      const text = window.activeTextEditor.document.lineAt(range.start.line).text;
      return window.showInformationMessage('Inline accepted ' + text);
    }),
  );
};
