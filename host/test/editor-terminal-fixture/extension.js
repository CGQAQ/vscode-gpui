const { commands, EventEmitter, TabInputTerminal, TerminalLocation, ViewColumn, window } = require('vscode');

exports.activate = context => {
  let terminal;
  let closed = 0;
  function command(id, fn) {
    context.subscriptions.push(commands.registerCommand('editorPty.' + id, fn));
  }
  command('open', (mode = 'editor') => {
    const data = new EventEmitter();
    const title = new EventEmitter();
    const location = {
      editor: TerminalLocation.Editor,
      panel: TerminalLocation.Panel,
      beside: { viewColumn: ViewColumn.Beside, preserveFocus: true },
      second: { viewColumn: ViewColumn.Two },
      child: { parentTerminal: terminal },
    }[mode];
    terminal = window.createTerminal({
      name: 'Fixture PTY', location,
      pty: {
        onDidWrite: data.event, onDidChangeName: title.event,
        open() { data.fire('Fixture ready\r\n'); },
        handleInput(text) {
          if (text === 'm') title.fire('Moved PTY');
          data.fire('typed ' + text + '\r\n');
        },
        close() { ++closed; data.dispose(); title.dispose(); },
      },
    });
  });
  command('inspect', () => {
    const tab = window.tabGroups.activeTabGroup.activeTab;
    window.showInformationMessage(JSON.stringify({
      editor: tab?.input instanceof TabInputTerminal,
      active: window.activeTerminal === terminal, closed,
    }));
  });
  command('show', () => terminal.show());
  command('hide', () => terminal.hide());
  command('dispose', () => terminal.dispose());
};
