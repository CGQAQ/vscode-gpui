// Tells in the status bar what it hears about terminals.
const { EventEmitter, ThemeColor, Uri, commands, window } = require('vscode');
const { existsSync } = require('node:fs');
const { basename, join } = require('node:path');

exports.activate = context => {
  const entry = window.createStatusBarItem('heard', 1, 1000);
  const heard = [];
  const tell = text => {
    heard.push(text);
    entry.text = '$(terminal) ' + heard.slice(-3).join(' · ');
    entry.show();
  };
  const of = terminal => `${terminal.name} ${terminal.state.shell}`;
  const ready = ({ terminal, shellIntegration }) => {
    if (shellIntegration?.cwd) tell(`ready ${of(terminal)} in ${basename(shellIntegration.cwd.fsPath)}`);
  };
  // It can start later than the shell that starts it.
  for (const terminal of window.terminals) {
    tell('there ' + of(terminal));
    ready({ terminal, shellIntegration: terminal.shellIntegration });
  }
  const on = (event, listener) => context.subscriptions.push(event(listener));
  on(window.onDidOpenTerminal, terminal => tell('opened ' + terminal.name));
  on(window.onDidCloseTerminal, ({ name, exitStatus }) => tell(`closed ${name} ${exitStatus.code} ${exitStatus.reason}`));
  on(window.onDidChangeTerminalShellIntegration, ready);
  on(window.onDidStartTerminalShellExecution, async ({ terminal, execution }) => {
    let output = '';
    for await (const part of execution.read()) output += part;
    // The console of Windows moves its cursor between the lines.
    const said = output.match(/said-\w+/)?.[0] ?? 'nothing';
    tell(`${terminal.name} ${said} ${execution.commandLine.isTrusted}`);
  });
  on(window.onDidEndTerminalShellExecution, ({ terminal, execution, exitCode }) =>
    tell(`${terminal.name} ended ${execution.commandLine.value.split(' ')[0]} ${exitCode}`));

  const command = (name, run) => context.subscriptions.push(commands.registerCommand('shells.' + name, run));
  command('run', line => { window.activeTerminal.shellIntegration.executeCommand(line); });
  command('variable', name => {
    const { env } = window.activeTerminal.shellIntegration;
    tell(`${name} ${env?.value[name]} ${env?.isTrusted}`);
  });
  command('look', async () => {
    const { name, dimensions, selection, processId } = window.activeTerminal;
    tell(`active ${name} ${dimensions.columns}x${dimensions.rows} ${await processId > 0} ${selection?.includes('said-typed')}`);
  });
  command('beside', home => {
    const git = 'C:\\Program Files\\Git\\bin\\bash.exe';
    window.createTerminal({
      name: 'Beside', shellPath: process.platform !== 'win32' ? '/bin/bash' : existsSync(git) ? git : undefined,
      env: { HOME: home, HISTFILE: join(home, 'history') }, iconPath: Uri.joinPath(context.extensionUri, 'icon.svg'),
      color: new ThemeColor('terminal.ansiGreen'), location: { parentTerminal: window.activeTerminal },
    }).show();
  });
  command('small', () => {
    const write = new EventEmitter(), size = new EventEmitter();
    window.createTerminal({ name: 'Small', pty: {
      onDidWrite: write.event, onDidOverrideDimensions: size.event,
      open({ columns }) {
        write.fire('room for more than 40: ' + (columns > 40));
        size.fire({ columns: 40, rows: 5 });
      },
      close() {},
      setDimensions({ columns }) { tell('room ' + (columns > 40)); },
    } }).show();
  });
};
