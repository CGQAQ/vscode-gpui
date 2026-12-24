const vscode = require('vscode');

function virtual(text, finish) {
  const write = new vscode.EventEmitter();
  const closed = new vscode.EventEmitter();
  return {
    onDidWrite: write.event, onDidClose: closed.event,
    open() {
      write.fire(text + '\r\n');
      if (finish) closed.fire(4);
    },
    handleInput(data) { write.fire('input ' + data + '\r\n'); },
    setDimensions({ columns, rows }) { write.fire('size ' + columns + 'x' + rows + '\r\n'); },
    close() { closed.fire(0); },
  };
}

exports.activate = context => {
  let terminal;
  const command = vscode.commands.registerCommand;
  const message = value => vscode.window.showInformationMessage(JSON.stringify(value));
  const task = new vscode.Task({ type: 'sample-pty', text: 'Task output' },
    vscode.TaskScope.Workspace, 'Custom', 'Sample',
    new vscode.CustomExecution(async definition => virtual(definition.text, true)));
  const asking = new vscode.CustomExecution(async definition => virtual(JSON.stringify(definition), true));
  context.subscriptions.push(
    vscode.tasks.registerTaskProvider('sample-pty', {
      provideTasks: () => [task],
      resolveTask: ({ definition, scope }) => definition.asks && new vscode.Task(definition, scope, 'Asks', 'Sample', asking),
    }),
    command('fixture.watch', async () => {
      const execution = new vscode.CustomExecution(async () => virtual('Watching'));
      await vscode.tasks.executeTask(new vscode.Task({ type: 'sample-pty' },
        vscode.TaskScope.Workspace, 'Watch', 'Sample', execution));
    }),
    command('fixture.named', async () => {
      const execution = new vscode.CustomExecution(async definition => virtual(JSON.stringify(definition)));
      await vscode.tasks.executeTask(new vscode.Task({ type: 'sample-pty', text: '${workspaceFolderBasename}', more: ['${nobody}', 1] },
        vscode.workspace.workspaceFolders[0], 'Named', 'Sample', execution));
    }),
    command('fixture.customTask', async () => {
      const [fetched] = await vscode.tasks.fetchTasks({ type: 'sample-pty' });
      await vscode.tasks.executeTask(fetched);
    }),
    command('fixture.splitPty', () => {
      const parentTerminal = vscode.window.createTerminal({ name: 'Left', pty: virtual('Left pane') });
      terminal = vscode.window.createTerminal({
        name: 'Right', pty: virtual('Right pane'), location: { parentTerminal },
      });
      context.subscriptions.push(parentTerminal, terminal,
        vscode.window.onDidChangeActiveTerminal(active => message({ active: active?.name ?? null })));
      terminal.show();
    }),
    command('fixture.splitShell', () => {
      terminal = vscode.window.createTerminal({ name: 'Child', location: { parentTerminal: terminal } });
      terminal.show();
    }),
    command('fixture.pty', () => {
      terminal = vscode.window.createTerminal({ name: 'Virtual', pty: virtual('Ready') });
      terminal.show(true);
      terminal.sendText('echo', false);
    }),
    command('fixture.shell', () => {
      const windows = process.platform === 'win32';
      terminal = vscode.window.createTerminal({
        name: 'Shell', shellPath: windows ? vscode.env.shell : '/bin/cat',
        shellArgs: windows ? ['/d', '/q'] : [], env: { TEST_GPUI: 'yes' },
      });
      terminal.show();
      terminal.sendText(windows ? 'echo hello' : 'hello');
      terminal.processId.then(pid => message({ pid }));
    }),
    command('fixture.integrated', () => {
      const cwd = vscode.workspace.workspaceFolders[0].uri.fsPath;
      const session = terminal = vscode.window.createTerminal({
        name: 'Integration', shellPath: '/bin/bash', cwd,
        env: { HOME: cwd, HISTFILE: null, BASH_ENV: null, PROMPT_COMMAND: null },
      });
      let run;
      const ready = vscode.window.onDidChangeTerminalShellIntegration(({ terminal, shellIntegration }) => {
        if (terminal !== session || !shellIntegration.cwd || run) return;
        ready.dispose();
        run = shellIntegration.executeCommand('printf "Result %s\\n" 42');
      });
      let stream;
      const start = vscode.window.onDidStartTerminalShellExecution(({ execution }) => {
        if (execution !== run) return;
        start.dispose();
        stream = (async () => {
          let output = '';
          for await (const chunk of execution.read()) output += chunk;
          return output;
        })();
      });
      const end = vscode.window.onDidEndTerminalShellExecution(async ({ execution, exitCode }) => {
        if (execution !== run) return;
        end.dispose();
        const output = await stream;
        message({ integrated: output?.trim() === 'Result 42' && execution.cwd?.fsPath === cwd &&
          exitCode === 0 && execution.commandLine.isTrusted, output, exitCode });
      });
      context.subscriptions.push(session, ready, start, end);
      session.show();
    }),
    command('fixture.env', (strictEnv, cwd) => {
      const env = context.environmentVariableCollection;
      env.append('TEST_GPUI', '-appended');
      env.getScoped({ workspaceFolder: vscode.workspace.workspaceFolders[0] }).replace('TEST_SCOPED', 'workspace');
      vscode.window.createTerminal({ name: 'Environment', env: { TEST_GPUI: 'base' }, cwd, strictEnv }).show();
    }),
    command('fixture.dispose', () => terminal.dispose()),
    vscode.window.onDidOpenTerminal(term => message({ opened: term.name })),
    vscode.window.onDidCloseTerminal(term => message({ closed: term.name, code: term.exitStatus?.code })),
  );
};
