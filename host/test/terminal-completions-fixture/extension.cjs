const { commands, EventEmitter, MarkdownString, TerminalCompletionItem, TerminalCompletionItemKind,
  TerminalCompletionList, window, workspace } = require('vscode');

exports.activate = () => {
  let waited = false;
  const provider = window.registerTerminalCompletionProvider({
    provideTerminalCompletions(terminal, { commandLine, cursorIndex }, token) {
      if (commandLine === 'wait') {
        window.showInformationMessage('waiting');
        return new Promise(resolve => token.onCancellationRequested(() => {
          window.showInformationMessage('canceled');
          resolve([{ label: 'stale', replacementRange: [0, 4] }]);
        }));
      }
      if (commandLine === 'once' && !waited) {
        waited = true;
        window.showInformationMessage('waiting');
        return new Promise(resolve => token.onCancellationRequested(() => resolve([])));
      }
      if (commandLine === 'folder') {
        return [{ label: 'here', detail: terminal.shellIntegration.cwd.fsPath, replacementRange: [0, 6] }];
      }
      if (commandLine.startsWith('ls ')) {
        return new TerminalCompletionList([], { cwd: workspace.workspaceFolders[0].uri,
          showFiles: true, showDirectories: false, globPattern: '**/*.js' });
      }
      if (commandLine === 'variable') {
        const { isTrusted, value } = terminal.shellIntegration.env;
        return [{ label: value.STAGE, detail: String(isTrusted), replacementRange: [0, 8] }];
      }
      const range = [commandLine.lastIndexOf(' ', cursorIndex - 1) + 1, commandLine.length];
      const help = new TerminalCompletionItem({ label: '--help', description: terminal.name },
        range, TerminalCompletionItemKind.Flag);
      help.documentation = new MarkdownString('Show **help**');
      return [help, { label: '--version', detail: String(cursorIndex), replacementRange: range },
        { label: 'bad\rcommand', replacementRange: range }, { label: '\x1b', replacementRange: range },
        { label: 'bad range', replacementRange: [0, commandLine.length + 1] }];
    },
  }, '-');
  commands.registerCommand('fixture.suggest', () => {
    const write = new EventEmitter();
    const terminal = window.createTerminal({ name: 'Suggest', pty: {
      onDidWrite: write.event,
      open() { write.fire('\x1b]633;A\x07$ \x1b]633;B\x07git '); },
      close() {},
      handleInput(text) {
        write.fire(text.replaceAll('\x7f', '\b \b').replaceAll('\r', '<executed>'));
      },
    } });
    terminal.show();
  });
  commands.registerCommand('fixture.count', () => {
    window.showInformationMessage(window.terminals.length + ' terminals');
  });
  commands.registerCommand('fixture.removeProvider', () => provider.dispose());
  commands.registerCommand('fixture.shell', () => { window.createTerminal({ shellPath: '/bin/bash' }); });
};
