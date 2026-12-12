const {
  commands, languages, workspace, window, Uri, Range, Position, SymbolKind,
  CallHierarchyItem, CallHierarchyIncomingCall, CallHierarchyOutgoingCall, TypeHierarchyItem,
  FoldingRange, FoldingRangeKind, EventEmitter, TextEdit,
  InlineValueText, InlineValueEvaluatableExpression, InlineValueVariableLookup, LinkedEditingRanges,
} = require('vscode');

exports.activate = context => {
  const other = Uri.joinPath(workspace.workspaceFolders[0].uri, 'other file.txt');
  const report = value => window.showInformationMessage(JSON.stringify(value));
  const run = (name, ...args) => commands.executeCommand('vscode.' + name, ...args);
  const insert = new Range(0, 3, 0, 7);
  const body = new Range(0, 0, 2, 1);
  const callSite = new Range(1, 2, 1, 6);
  const call = (name, uri) => new CallHierarchyItem(SymbolKind.Function, name, 'example', uri, body, insert);
  const type = (name, uri) => new TypeHierarchyItem(SymbolKind.Class, name, 'module', uri, body, insert);
  function registerCalls(language) {
    const known = new WeakSet();
    function remember(name, uri) {
      const item = call(name, uri);
      known.add(item);
      return item;
    }
    return languages.registerCallHierarchyProvider(language, {
      prepareCallHierarchy(doc, position) {
        if (!position.isEqual(insert.start)) return;
        return remember(doc.getText(insert), doc.uri);
      },
      provideCallHierarchyIncomingCalls(item, token) {
        if (item.name === 'wait') {
          report('waiting for calls');
          return new Promise(resolve => token.onCancellationRequested(() => {
            report('cancelled calls');
            resolve([]);
          }));
        }
        if (!known.has(item)) throw new Error('Lost provider identity');
        return [new CallHierarchyIncomingCall(remember(language + ' caller', other), [callSite])];
      },
      provideCallHierarchyOutgoingCalls(item) {
        if (!known.has(item)) throw new Error('Lost provider identity');
        return [new CallHierarchyOutgoingCall(remember(item.name + ' child', other), [callSite])];
      },
    });
  }
  const calls = registerCalls('javascript');
  const types = languages.registerTypeHierarchyProvider('javascript', {
    prepareTypeHierarchy(doc) { return [type('First', doc.uri), type('Second', doc.uri)]; },
    provideTypeHierarchySupertypes(item) { return [type(item.name + ' parent', item.uri)]; },
    provideTypeHierarchySubtypes(item) { return [type(item.name + ' child', other)]; },
  });
  const changed = new EventEmitter();
  let refreshed = false;
  const folds = languages.registerFoldingRangeProvider('javascript', {
    onDidChangeFoldingRanges: changed.event,
    provideFoldingRanges(doc, _context, token) {
      if (doc.getText() === 'waiting for folds') {
        report('folding started');
        return new Promise(resolve => token.onCancellationRequested(() => {
          report('folding cancelled');
          resolve([]);
        }));
      }
      if (!refreshed) {
        refreshed = true;
        changed.fire();
        return [];
      }
      return [
        new FoldingRange(1, 2, FoldingRangeKind.Comment),
        new FoldingRange(0, 2, FoldingRangeKind.Region),
        new FoldingRange(0, 1), new FoldingRange(1, 1), new FoldingRange(1, 999),
      ];
    },
  });
  const prepare = uri => run('prepareCallHierarchy', uri, new Position(0, 3));
  const formatter = languages.registerOnTypeFormattingEditProvider('javascript', {
    async provideOnTypeFormattingEdits(doc, pos, ch, options, token) {
      if (ch === '}') {
        await report('waiting');
        return new Promise(resolve => token.onCancellationRequested(() => {
          report('cancelled');
          resolve([]);
        }));
      }
      const indent = options.insertSpaces ? ' '.repeat(options.tabSize) : '\t';
      return [TextEdit.insert(new Position(pos.line, 0), indent)];
    },
  }, ';', '}', '\n');
  const values = languages.registerInlineValuesProvider('javascript', {
    onDidChangeInlineValues: changed.event,
    provideInlineValues(doc, range, frame) {
      return [
        new InlineValueText(range, doc.getText(frame.stoppedLocation) + ':' + frame.frameId),
        new InlineValueVariableLookup(insert, 'demo', false),
        new InlineValueEvaluatableExpression(callSite, 'demo()'),
      ];
    },
  });
  context.subscriptions.push(
    calls, registerCalls('plaintext'), types, changed, folds, formatter, values,
    languages.registerLinkedEditingRangeProvider('javascript', {
      provideLinkedEditingRanges() {
        return new LinkedEditingRanges([callSite, insert], /[a-z]+/);
      },
    }),
    commands.registerCommand('hierarchy.ready', () => report('ready')),
    commands.registerCommand('hierarchy.values', async () => {
      const uri = window.activeTextEditor.document.uri;
      const query = () => run('executeInlineValueProvider', uri, body, { frameId: 43, stoppedLocation: insert });
      const [text, variable, expression] = await query();
      changed.fire();
      values.dispose();
      return report([
        text.text, text.range.isEqual(body), variable.variableName, variable.caseSensitiveLookup,
        expression.expression, expression.range.isEqual(callSite), await query(),
      ]);
    }),
    commands.registerCommand('hierarchy.format', async () => {
      const uri = window.activeTextEditor.document.uri;
      const query = ch => run('executeFormatOnTypeProvider', uri, callSite.end, ch, { tabSize: 3, insertSpaces: true });
      const [edit] = await query(';');
      const missed = await query(',');
      formatter.dispose();
      return report([edit instanceof TextEdit, edit.range.start.line, edit.newText, missed, await query(';')]);
    }),
    commands.registerCommand('hierarchy.roundTrip', async () => {
      const uri = window.activeTextEditor.document.uri;
      const [root] = await prepare(uri);
      const [incoming] = await run('provideIncomingCalls', root);
      const [outgoing] = await run('provideOutgoingCalls', incoming.from);
      const roots = await run('prepareTypeHierarchy', uri, insert.start);
      const [parent] = await run('provideSupertypes', roots[1]);
      const [child] = await run('provideSubtypes', parent);
      return report([
        root.name, root instanceof CallHierarchyItem, root.uri instanceof Uri, root.selectionRange.isEqual(insert),
        incoming instanceof CallHierarchyIncomingCall, incoming.from.name, incoming.fromRanges[0].isEqual(callSite),
        outgoing instanceof CallHierarchyOutgoingCall, outgoing.to.name, outgoing.to.uri.toString() === other.toString(),
        roots.length, parent instanceof TypeHierarchyItem, child.name,
      ]);
    }),
    commands.registerCommand('hierarchy.sessions', async () => {
      const uri = window.activeTextEditor.document.uri;
      const [first] = await prepare(uri);
      const [second] = await prepare(other);
      const incoming = item => run('provideIncomingCalls', item);
      const labels = [(await incoming(first))[0].from.name, (await incoming(second))[0].from.name];
      let last;
      for (let i = 0; i < 9; i++) [last] = await prepare(uri);
      const evicted = (await incoming(first)).length;
      const kept = (await incoming(second)).length;
      calls.dispose();
      return report([...labels, evicted, kept, (await incoming(last)).length, (await prepare(uri)).length]);
    }),
    commands.registerCommand('hierarchy.folds', async () => {
      const fold = () => run('executeFoldingRangeProvider', window.activeTextEditor.document.uri);
      const syntax = await fold();
      folds.dispose();
      return report([syntax, await fold()]);
    }),
  );
};
