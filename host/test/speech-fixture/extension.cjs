// Deterministic events from an ordinary extension. No microphone, speakers,
// network requests or device permissions are needed by the test provider.
const v = require('vscode');

exports.activate = context => {
  const report = value => v.window.showInformationMessage(JSON.stringify(value));
  const calls = [];
  let speech, live, mode = 'normal', last;
  const listen = (kind, token, options) => {
    calls.push([kind, options?.language]);
    const events = last = new v.EventEmitter();
    token.onCancellationRequested(() => {
      calls.push(['cancel', kind]);
      events.dispose();
      if (mode === 'wait' || mode === 'creating') report('cancelled');
    });
    return events;
  };
  function begin(events, statuses) {
    if (mode === 'wait' || mode === 'manual') return setImmediate(() => report('ready'));
    setImmediate(() => {
      for (const event of statuses) events.fire(event);
    });
  }
  function register(identifier) {
    speech = v.speech.registerSpeechProvider(identifier, {
      async provideSpeechToTextSession(token, options) {
        const events = listen('dictate', token, options);
        const status = v.SpeechToTextStatus;
        if (mode === 'creating') {
          report('creating');
          await new Promise(resolve => token.onCancellationRequested(resolve));
        }
        if (mode === 'missing') return;
        begin(events, [
          { status: status.Started }, { status: status.Recognizing, text: 'interim' },
          { status: status.Recognized, text: 'voice' }, { status: status.Recognized, text: 'sample 🌈' },
          { status: status.Stopped },
        ]);
        return { onDidChange: events.event };
      },
      provideTextToSpeechSession(token, options) {
        const events = listen('read', token, options);
        const status = v.TextToSpeechStatus;
        return {
          onDidChange: events.event,
          async synthesize(text) {
            calls.push(['synthesize', text]);
            if (mode === 'throw') throw new Error('private-provider ' + text);
            if (mode === 'error') return events.fire({ status: status.Error, text: 'private-provider' });
            if (mode === 'wait') return report('ready');
            events.fire({ status: status.Started });
            events.fire({ status: status.Stopped });
            if (mode === 'native' && text === 'source') report('selection read');
          },
        };
      },
      provideKeywordRecognitionSession(token) {
        const events = listen('keyword', token);
        begin(events, [{ status: v.KeywordRecognitionStatus.Recognized, text: 'example' }]);
        return { onDidChange: events.event };
      },
    });
    context.subscriptions.push(speech);
  }
  register('sample');
  live = v.speech.registerVoiceLiveSessionProvider('test-live', {
    async provideVoiceLiveSession(offer, token) {
      calls.push(['voice', offer === undefined]);
      if (mode === 'wait') {
        report('ready');
        await new Promise(resolve => token.onCancellationRequested(resolve));
        report('cancelled');
      }
      return { available: true };
    },
  });
  context.subscriptions.push(live, v.commands.registerCommand('test.speech', async (op, value) => {
    if (op === 'calls') return report(calls);
    if (op === 'mode') {
      mode = value;
      if (mode === 'native') {
        const selected = () => {
          const editor = v.window.activeTextEditor;
          if (editor?.document.getText(editor.selection) === 'source') report('speech selection ready');
        };
        context.subscriptions.push(v.window.onDidChangeTextEditorSelection(selected),
          v.window.onDidChangeActiveTextEditor(selected));
        selected();
        return report('speech fixture ready');
      }
    }
    if (op === 'emit') last.fire(value);
    if (op === 'second') register('second');
    if (op === 'replace') { speech.dispose(); register('replacement'); }
    if (op === 'dispose') { speech.dispose(); live.dispose(); }
    if (op === 'request') await v.commands.executeCommand('workbench.action.speech.startDictation');
    report('done');
  }));
};
