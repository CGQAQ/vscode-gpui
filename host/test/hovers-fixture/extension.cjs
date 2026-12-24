const {
  commands, languages, window, CodeAction, CodeActionKind, Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity,
  Hover, Location, MarkdownString, Range, Uri, VerboseHover,
} = require('vscode');

const report = value => window.showInformationMessage(JSON.stringify(value));

exports.activate = context => {
  let finish;
  const range = (a, b, line = 0) => new Range(line, a, line, b);
  const level = n => new VerboseHover('level ' + n, range(0, 3), n < 2, n > 0);
  const action = (title, kind, more) => {
    const result = new CodeAction(title, kind);
    result.command = { command: 'hovers.done', title, arguments: [title] };
    return Object.assign(result, more);
  };
  const page = title => ({ command: 'hovers.done', title, arguments: ['page'] });
  const problems = languages.createDiagnosticCollection('hovers');
  const { Empty, QuickFix, RefactorExtract, RefactorInline, SourceOrganizeImports, SourceFixAll, Notebook } = CodeActionKind;
  const actions = {
    fix: [action('Later fix', QuickFix), action('Best fix', QuickFix, { isPreferred: true })],
    mix: [
      action('Do more', Empty.append('other')), action('Inline it', RefactorInline), action('Extract it', RefactorExtract),
      action('Sort imports', SourceOrganizeImports), action('In a notebook', Notebook), action('Fix it', QuickFix),
      action('Move it', CodeActionKind.RefactorMove, { disabled: { reason: 'Select a symbol first' } }),
    ],
    all: [action('Repair everything', SourceFixAll)],
    help: [
      action('Mend it', QuickFix, { diagnostics: [new Diagnostic(range(0, 4), 'Broken')] }),
      action('Turn it', CodeActionKind.RefactorRewrite),
      action('Move it', CodeActionKind.RefactorMove, { disabled: { reason: 'Not now' } }),
    ],
  };
  context.subscriptions.push(
    problems,
    languages.registerHoverProvider('plaintext', {
      async provideHover(doc, position, token, context) {
        const word = doc.getText(doc.getWordRangeAtPosition(position));
        if (word === 'abc') {
          const [text] = context?.previousHover?.contents ?? [];
          const before = text?.value ?? text;
          const step = context?.verbosityDelta ?? 0;
          return level(before ? Number(before.at(-1)) + step : 0);
        }
        if (word === 'slow') return new Promise(resolve => { finish = () => resolve(new Hover('late')); });
        const some = new MarkdownString('[run](command:hovers.done)');
        some.isTrusted = { enabledCommands: ['hovers.done'] };
        const all = new MarkdownString('all');
        all.isTrusted = true;
        if (word === 'trust') return new Hover([some, all, 'none', '  ']);
      },
    }),
    languages.registerHoverProvider('plaintext', { provideHover: () => new Hover('second', range(1, 2)) }),
    languages.registerDefinitionProvider('plaintext', {
      provideDefinition(doc, position) {
        const word = doc.getText(doc.getWordRangeAtPosition(position));
        const here = new Location(doc.uri, new Range(1, 2, 2, 7));
        if (word === 'other') return new Location(Uri.joinPath(doc.uri, '..', 'other.cfg'), range(0, 4, 1));
        return word === 'abc' ? here : word === 'trust' ? [here, new Location(doc.uri, range(0, 1))] : undefined;
      },
    }),
    languages.registerCodeActionsProvider('plaintext', {
      provideCodeActions(doc, at) {
        const word = doc.getText(doc.getWordRangeAtPosition(at.start));
        return (actions[word] ?? []).map(item => Object.assign(new CodeAction(item.title, item.kind), item));
      },
    }, {
      providedCodeActionKinds: [QuickFix, CodeActionKind.Refactor, CodeActionKind.Source, Empty.append('other')],
      documentation: [
        { kind: QuickFix, command: page('About fixes') }, { kind: Empty, command: page('About everything') },
        { kind: CodeActionKind.Refactor, command: page('About refactoring') },
      ],
    }),
    commands.registerCommand('hovers.done', report),
    commands.registerCommand('hovers.finish', () => finish()),
    commands.registerCommand('hovers.problem', () => {
      const uri = window.activeTextEditor.document.uri;
      const problem = new Diagnostic(range(0, 3), 'Broken', DiagnosticSeverity.Warning);
      problem.code = { value: 'E1', target: Uri.parse('https://example.com/E1') };
      problem.relatedInformation = [new DiagnosticRelatedInformation(new Location(uri, range(2, 7, 1)), 'Declared here')];
      const plain = new Diagnostic(range(0, 1), 'Plain', DiagnosticSeverity.Hint);
      plain.code = { value: 7, target: Uri.parse('command:hovers.done') };
      problems.set(uri, [problem, plain]);
    }),
  );
};
