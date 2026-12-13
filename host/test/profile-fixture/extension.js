const vscode = require('vscode');

exports.activate = context => {
  const create = () => vscode.window.registerTerminalProfileProvider('fixture.virtual', {
    async provideTerminalProfile() {
      const write = new vscode.EventEmitter();
      const title = new vscode.EventEmitter();
      return new vscode.TerminalProfile({
        name: 'Profile PTY',
        pty: {
          onDidWrite: write.event,
          onDidChangeName: title.event,
          open() { write.fire('Profile ready: issue 42\r\n'); },
          handleInput(data) {
            if (data === 'rename') title.fire('Renamed PTY');
            else write.fire('key ' + data + '\r\n');
          },
          close() { write.dispose(); title.dispose(); },
        },
      });
    },
  });
  let virtual = create();
  context.subscriptions.push(
    vscode.commands.registerCommand('fixture.hideProfile', () => {
      const terminal = vscode.window.activeTerminal;
      terminal.hide();
      vscode.window.showInformationMessage(JSON.stringify(terminal.name));
    }),
    vscode.commands.registerCommand('fixture.toggleProfile', () => {
      if (virtual) {
        virtual.dispose();
        virtual = undefined;
      } else {
        virtual = create();
        context.subscriptions.push(virtual);
      }
      vscode.window.showInformationMessage(JSON.stringify(!!virtual));
    }),
  );
  const processProfile = vscode.window.registerTerminalProfileProvider('fixture.process', {
    provideTerminalProfile() {
      const windows = process.platform === 'win32';
      return new vscode.TerminalProfile({
        name: 'Profile process', shellPath: windows ? vscode.env.shell : '/bin/cat',
        shellArgs: windows ? ['/d'] : ['-u'],
        env: { TEST_PROFILE: 'active' }, message: 'Profile process ready',
      });
    },
  });
  let provider;
  const register = vscode.commands.registerCommand('fixture.profileLinks', () => {
    provider = vscode.window.registerTerminalLinkProvider({
      provideTerminalLinks({ line, terminal }) {
        const start = line.indexOf('issue 42');
        if (start === -1) return [];
        return [
          { startIndex: start, length: 8, tooltip: 'Open issue', source: terminal.name },
          { startIndex: -1, length: 2 }, { startIndex: 1, length: line.length },
        ];
      },
      handleTerminalLink(link) {
        vscode.window.showInformationMessage(JSON.stringify({ source: link.source, offset: link.startIndex }));
      },
    });
    context.subscriptions.push(provider);
  });
  const unregister = vscode.commands.registerCommand('fixture.removeProfileLinks', () => provider.dispose());
  context.subscriptions.push(virtual, processProfile, register, unregister);
};
