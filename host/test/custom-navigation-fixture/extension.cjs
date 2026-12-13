const v = require('vscode');

const report = value => v.window.showInformationMessage(JSON.stringify(value));
const position = p => [p.line, p.character];
const selected = s => s && [position(s.anchor), position(s.active)];
const render = (panel, action, line) => {
  panel.webview.html = '<!doctype html><body>' + action + ':' + line + '</body>';
};

exports.activate = context => {
  const events = [], opened = new WeakMap(), editors = new Map();
  let hold, resume, registration;
  const command = (name, callback) => context.subscriptions.push(v.commands.registerCommand('test.navigation.' + name, callback));
  command('inspect', () => report(events.splice(0)));
  command('select', (path, ...values) => {
    for (const value of values) editors.get(path)?.(value ? new v.Selection(...value) : undefined);
  });
  command('unregister', () => registration.dispose());
  command('hold', action => { hold = action; return report('armed'); });
  command('resume', () => resume());
  function wait(action, token) {
    if (action !== hold) return;
    hold = undefined;
    return new Promise(resolve => {
      resume = resolve;
      token?.onCancellationRequested(() => {
        report('cancelled');
        resolve();
      });
      report('waiting');
    });
  }

  const provider = {
    async resolveCustomTextEditor(doc, panel) {
      render(panel, 'open', 0);
      await new Promise(resolve => setImmediate(resolve));
      opened.set(panel, doc);
    },
    async resolveCustomTextEditorNavigation(doc, panel, token) {
      const path = doc.uri.fsPath;
      events.push(['resolve', path, opened.get(panel) === doc, doc.version]);
      await wait('resolve', token);
      const changes = new v.EventEmitter();
      const states = new WeakSet();
      let line = 0, selection = new v.Selection(0, 2, 0, 2);
      const select = next => { selection = next; changes.fire(next); };
      editors.set(path, select);
      return {
        get selection() { return selection; },
        onDidChangeSelection: changes.event,
        async revealRange(range, options, cancellation) {
          const next = options.selection;
          const action = next ? 'commit' : 'preview';
          events.push([action, path, range instanceof v.Range, position(range.start), position(range.end),
            options.preserveFocus, next instanceof v.Selection, selected(next)]);
          await wait('reveal', cancellation);
          if (cancellation.isCancellationRequested) return;
          line = range.start.line;
          if (next) select(next);
          render(panel, action, line);
        },
        async captureViewState() {
          const state = { line, selection };
          states.add(state);
          events.push(['capture', path, line]);
          render(panel, 'capture', line);
          await wait('capture');
          return state;
        },
        async restoreViewState(state, cancellation) {
          // A serialized copy, another panel's state or duplicate restoration
          // cannot pass this per-controller identity check.
          events.push(['restore', path, states.delete(state), state.line]);
          await wait('restore', cancellation);
          if (cancellation.isCancellationRequested) return;
          line = state.line;
          select(state.selection);
          render(panel, 'restore', line);
        },
        dispose() {
          events.push(['dispose', path]);
          if (editors.get(path) === select) editors.delete(path);
          changes.dispose();
        },
      };
    },
  };
  try {
    registration = v.window.registerCustomEditorProvider('gpui.navigation', provider);
  } catch (error) {
    if (!String(error).includes('customTextEditorNavigation')) throw error;
    events.push(['blocked']);
    return;
  }
  context.subscriptions.push(registration, v.languages.registerDocumentSymbolProvider(
    { scheme: 'file', pattern: '**/*.navdoc' }, {
      provideDocumentSymbols(doc) {
        const symbols = [];
        for (let i = 0; i < doc.lineCount; i++) {
          const heading = doc.lineAt(i);
          if (!heading.text.startsWith('# ')) continue;
          const body = doc.lineAt(Math.min(i + 1, doc.lineCount - 1));
          symbols.push(new v.DocumentSymbol(heading.text.slice(2), 'Heading', v.SymbolKind.Namespace,
            new v.Range(heading.range.start, body.range.end), new v.Range(i, 2, i, heading.text.length)));
        }
        return symbols;
      },
    }));
};
