// A task, a debugger and tests for a folder that another extension provides.
// All of them run in this extension, because nothing else can read the files.
const vscode = require('vscode');

const { debug, tasks, tests, window, workspace, EventEmitter, Position, Range, Uri } = vscode;
const root = () => workspace.workspaceFolders[0].uri;
const lines = async uri => Buffer.from(await workspace.fs.readFile(uri)).toString().trimEnd().split('\n');

/** A terminal that says something, and ends if there is a code for it. */
function terminal(run, code) {
  const write = new EventEmitter(), close = new EventEmitter();
  return { onDidWrite: write.event, onDidClose: close.event, close() {}, async open() {
    await run(text => write.fire(text + '\r\n'));
    if (code !== undefined) close.fire(code);
  } };
}

/** Every line of a file is a problem. */
const count = new vscode.CustomExecution(async ({ file }) => terminal(async say => {
  for (const [at, line] of (await lines(Uri.joinPath(root(), file))).entries()) say(`${file}:${at + 1}: Buy ${line}`);
}, 0));

/** Stops at the breakpoints of the file. The configuration has its path, and the editor names it by its address. */
function debugger_() {
  const sent = new EventEmitter();
  let seq = 0, config, file, points = [], at = 0, text;
  const send = message => sent.fire({ seq: ++seq, ...message });
  const event = (event, body) => send({ type: 'event', event, body });
  const go = () => {
    const next = points.find(line => line > at);
    if (!next) return event('terminated');
    at = next;
    event('output', { category: 'stdout', output: `Line ${at} is ${text[at - 1]}.\n`, source: { path: file }, line: at });
    event('stopped', { reason: 'breakpoint', threadId: 1 });
  };
  const answers = {
    initialize: () => ({ supportsConfigurationDoneRequest: true, supportsLoadedSourcesRequest: true }),
    launch: args => { config = args; file = String(root().with({ path: config.program })); },
    setBreakpoints: ({ source, breakpoints }) => {
      if (source.path === file) points = breakpoints.map(({ line }) => line);
      return { breakpoints: breakpoints.map(({ line }, id) => ({ id, line, verified: source.path === file, source })) };
    },
    threads: () => ({ threads: [{ id: 1, name: 'main' }] }),
    stackTrace: () => ({ stackFrames: [{ id: 1, name: 'shopping', line: at, column: 1, source: { path: file } }] }),
    scopes: () => ({ scopes: [{ name: 'Local', variablesReference: 1, expensive: false }] }),
    variables: () => ({ variables: [{ name: 'line', value: text[at - 1], variablesReference: 0 }] }),
    evaluate: ({ expression }) => ({ result: JSON.stringify(config[expression] ?? null), variablesReference: 0 }),
    loadedSources: () => ({ sources: [{ path: file }] }),
    continue: () => ({ allThreadsContinued: true }),
  };
  return new vscode.DebugAdapterInlineImplementation({
    onDidSendMessage: sent.event, dispose() {},
    async handleMessage(message) {
      if (message.type === 'response') {
        event('output', { category: 'stdout', output: `Terminal: ${message.success} ${message.message}\n` });
        return go();
      }
      const { command, arguments: args } = message;
      const body = answers[command]?.(args);
      if (command === 'launch') text = await lines(Uri.parse(file));
      send({ type: 'response', request_seq: message.seq, command, success: true, body });
      if (command === 'launch') event('initialized');
      if (command === 'configurationDone' && config.console) send({ type: 'request', command: 'runInTerminal', arguments: { cwd: '', args: ['nothing'] } });
      else if (command === 'configurationDone' || command === 'continue') go();
    },
  });
}

function testing(context) {
  const controller = tests.createTestController('tools', 'Tools');
  context.subscriptions.push(controller);
  const file = Uri.joinPath(root(), 'notes/today.txt');
  const item = controller.createTestItem('bread', 'has bread', file);
  item.range = new Range(1, 0, 1, 5);
  controller.items.add(item);
  const start = request => {
    const run = controller.createTestRun(request);
    run.started(item);
    return run;
  };
  controller.createRunProfile('Run', vscode.TestRunProfileKind.Run, async request => {
    const run = start(request), text = await lines(file);
    run.appendOutput(`Read ${text.length} lines\r\n`);
    if (text.includes('Bread')) run.passed(item, 5);
    else run.failed(item, Object.assign(new vscode.TestMessage('There is no bread.'), { location: new vscode.Location(file, new Position(0, 0)) }));
    run.end();
  }, true);
  const covers = controller.createRunProfile('Coverage', vscode.TestRunProfileKind.Coverage, request => {
    const run = start(request);
    run.passed(item, 5);
    run.addCoverage(new vscode.FileCoverage(file, new vscode.TestCoverageCount(1, 2)));
    run.end();
  }, true);
  covers.loadDetailedCoverage = async () => [new vscode.StatementCoverage(1, new Position(0, 0)), new vscode.StatementCoverage(0, new Position(1, 0))];
}

/** Changes that nobody but this extension knows. */
function changes(context) {
  const [today, later] = ['today', 'later'].map(name => Uri.joinPath(root(), `notes/${name}.txt`));
  const source = vscode.scm.createSourceControl('tools', 'Drawer Notes', root()), group = source.createResourceGroup('changes', 'Changes');
  group.resourceStates = [{ resourceUri: today, command: { command: 'vscode.diff', title: 'Compare', arguments: [later, today, 'today.txt (Changes)'] } }];
  source.quickDiffProvider = { provideOriginalResource: uri => uri.path === today.path ? later : undefined };
  source.inputBox.placeholder = 'What is new?';
  source.acceptInputCommand = { command: 'tools.commit', title: 'Commit' };
  context.subscriptions.push(source, vscode.commands.registerCommand('tools.commit', () => {
    window.showInformationMessage(`Committed ${source.inputBox.value}.`);
    source.inputBox.value = '';
    group.resourceStates = [];
  }));
}

exports.activate = context => {
  context.subscriptions.push(
    vscode.commands.registerCommand('tools.changes', () => changes(context)),
    vscode.commands.registerCommand('tools.texts', () => window.showInformationMessage(JSON.stringify(vscode.workspace.textDocuments.map(doc => String(doc.uri))))),
    vscode.commands.registerCommand('tools.terminal', async (shell, options) => {
      const made = shell ? window.createTerminal(options ?? 'A shell') : window.createTerminal({ name: 'Written', pty: terminal(say => say('Nobody started a program.')) });
      made.show();
    }),
    debug.registerDebugConfigurationProvider('tools', { resolveDebugConfiguration: (folder, config) => ({ ...config, folder: folder && String(folder.uri) }) }),
    debug.registerDebugAdapterDescriptorFactory('tools', { createDebugAdapterDescriptor: debugger_ }),
    tasks.registerTaskProvider('tools', {
      provideTasks: () => [
        new vscode.Task({ type: 'tools', file: 'notes/today.txt' }, workspace.workspaceFolders[0], 'today', 'tools', count, '$tools'),
        new vscode.Task({ type: 'tools', file: 'shell' }, workspace.workspaceFolders[0], 'shell', 'tools', new vscode.ShellExecution('tool')),
      ],
      resolveTask: ({ definition, scope, name }) => new vscode.Task(definition, scope, name, 'tools', count, '$tools'),
    }),
  );
  if (workspace.workspaceFolders) testing(context);
};
