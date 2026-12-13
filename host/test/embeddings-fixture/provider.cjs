const v = require('vscode');
const say = value => v.window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  let registrations, mode;
  const calls = [];
  async function provide(input, token, legacy) {
    calls.push([legacy ? 'vector' : 'embeddings', input.length]);
    if (mode === 'blocked') {
      await new Promise(resolve => {
        token.onCancellationRequested(() => { say('cancelled by host'); resolve(); });
        say('running');
      });
      // Return a result after cancellation to exercise stale reply handling.
    }
    if (mode === 'throw') throw new Error('private-provider-error');
    if (mode === 'missing') return;
    if (mode === 'count') return [];
    const rows = input.map((text, index) => {
      if (mode === 'dimension') return Array(index + 1).fill(1);
      if (mode === 'nonfinite') return [Infinity];
      if (mode === 'oversized') return new Array(65537).fill(1);
      if (mode === 'zero') return [0, 0];
      if (legacy) return text === 'first' ? [1e300, 0] : [-1e-300, 0];
      return text === 'first' ? [3, 4] : [0, 1];
    });
    return legacy ? rows : rows.map(values => ({ values, unrequested: 'private-output' }));
  }
  function register() {
    registrations = v.Disposable.from(
      v.lm.registerEmbeddingsProvider('example.model', { provideEmbeddings: (text, token) => provide(text, token, false) }),
      v.ai.registerEmbeddingVectorProvider('legacy.model', { provideEmbeddingVector: (text, token) => provide(text, token, true) }),
    );
    context.subscriptions.push(registrations);
  }
  register();
  context.subscriptions.push(v.commands.registerCommand('test.provider', (op, value) => {
    if (op === 'calls') return say(calls.splice(0));
    if (op === 'mode') mode = value;
    if (op === 'dispose' || op === 'replace') registrations.dispose();
    if (op === 'replace' || op === 'register') register();
    if (op === 'duplicate' || op === 'invalid') {
      try { v.lm.registerEmbeddingsProvider(op === 'invalid' ? 'bad\nmodel' : 'example.model', {}); }
      catch (error) { return say(error.message); }
    }
    return say('done');
  }));
};
