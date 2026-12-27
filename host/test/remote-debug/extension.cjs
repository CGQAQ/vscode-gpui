// Debugs and tests on the computer with the folder. `with` in a configuration
// says how the debugger is reached.
const vscode = require('vscode');
const { createServer } = require('node:net');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const { connect, serve } = require('./adapter.cjs');

const { debug, tests, workspace, Uri, Range, Position } = vscode;
const side = process.env.CODE_GPUI_SIDE ?? 'here';

const listen = (server, ...at) => new Promise((resolve, reject) => server.once('error', reject).listen(...at, () => resolve(server.address())));

function inline() {
  const emitter = new vscode.EventEmitter(), receive = connect(message => emitter.fire(message), 'extension');
  return new vscode.DebugAdapterInlineImplementation({ onDidSendMessage: emitter.event, handleMessage: receive, dispose() {} });
}

function testing(context) {
  const controller = tests.createTestController('boxed', 'Boxed');
  context.subscriptions.push(controller);
  const app = Uri.joinPath(workspace.workspaceFolders[0].uri, 'app.js');
  const item = controller.createTestItem('adds', 'adds', app);
  item.range = new Range(1, 0, 1, 5);
  controller.items.add(item);
  controller.createRunProfile('Run', vscode.TestRunProfileKind.Run, request => {
    const run = controller.createTestRun(request), message = new vscode.TestMessage('Failed ' + side);
    message.location = new vscode.Location(app, new Position(1, 0));
    run.started(item);
    run.appendOutput(`Tested ${side}\r\n`);
    run.failed(item, message);
    run.end();
  }, true);
  controller.createRunProfile('Debug', vscode.TestRunProfileKind.Debug, async request => {
    const run = controller.createTestRun(request), end = () => { over.dispose(); run.end(); };
    const over = debug.onDidTerminateDebugSession(end);
    run.token.onCancellationRequested(end);
    if (!await debug.startDebugging(workspace.workspaceFolders[0], { type: 'boxed', request: 'launch', name: 'Test', program: app.fsPath }, { testRun: run })) end();
  }, true);
  const covers = controller.createRunProfile('Coverage', vscode.TestRunProfileKind.Coverage, request => {
    const run = controller.createTestRun(request);
    run.started(item);
    run.passed(item, 5);
    run.addCoverage(new vscode.FileCoverage(app, new vscode.TestCoverageCount(1, 2)));
    run.end();
  }, true);
  covers.loadDetailedCoverage = async () => [new vscode.StatementCoverage(1, new Position(0, 0)), new vscode.StatementCoverage(0, new Position(1, 0))];
}

exports.activate = context => {
  const servers = [], type = context.extension.packageJSON.name;
  const keep = server => (servers.push(server), server);
  context.subscriptions.push(
    { dispose() { for (const server of servers) server.close(); } },
    vscode.commands.registerCommand(type + '.pickProcess', () => 'a process ' + side),
    vscode.commands.registerCommand(type + '.end', () => { process.kill(process.pid, 'SIGKILL'); }),
    debug.registerDebugConfigurationProvider(type, {
      provideDebugConfigurations: folder => [{ type, request: 'launch', name: 'Found ' + side, program: join(folder.uri.fsPath, 'app.js') }],
    }, vscode.DebugConfigurationProviderTriggerKind.Dynamic),
    debug.registerDebugConfigurationProvider(type, {
      resolveDebugConfiguration: (folder, config) => ({ ...config, resolved: side + ' ' + (folder ? folder.uri.scheme : 'no folder') }),
    }),
    debug.registerDebugAdapterDescriptorFactory(type, {
      async createDebugAdapterDescriptor({ configuration }, executable) {
        switch (configuration.with) {
          case 'server': {
            const { port } = await listen(keep(createServer(socket => serve(socket, socket, 'server'))), 0, '127.0.0.1');
            return new vscode.DebugAdapterServer(port);
          }
          case 'pipe': {
            const path = process.platform === 'win32' ? '\\\\.\\pipe\\boxed-' + process.pid : join(tmpdir(), 'boxed.sock');
            await listen(keep(createServer(socket => serve(socket, socket, 'pipe'))), path);
            return new vscode.DebugAdapterNamedPipeServer(path);
          }
          case 'extension': return inline();
          // `node` of the manifest would be another one on each computer.
          default: return new vscode.DebugAdapterExecutable(process.execPath, executable?.args ?? [join(__dirname, 'adapter.cjs')]);
        }
      },
    }),
  );
  // The copy for this computer only debugs.
  if (workspace.workspaceFolders && type === 'boxed') testing(context);
};
