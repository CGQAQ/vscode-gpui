const { window, commands, Uri, TerminalQuickFixTerminalCommand: Command, TerminalQuickFixOpener: Open } = require('vscode');

exports.activate = context => {
  const emit = value => window.showInformationMessage(JSON.stringify(value));
  const identity = {};
  identity.self = identity;
  let registration;
  const register = () => {
    registration = window.registerTerminalQuickFixProvider('test.result', {
      provideTerminalQuickFixes({ commandLine, commandLineMatch: cmd, outputMatch: { regexMatch: match, outputLines } }, token) {
        if (cmd.groups.number === '0') {
          emit({ waiting: true });
          return new Promise(resolve => token.onCancellationRequested(() => {
            emit({ cancelled: true });
            resolve(new Command('should never appear'));
          }));
        }
        if (cmd.input !== commandLine || cmd.index !== 0 || match.input !== outputLines.join('\n')) {
          throw new Error('Missing RegExp match metadata');
        }
        const value = match.groups.value;
        return [
          { command: 'fix.inspect', title: 'Explain result ' + value, arguments: [identity, value, cmd.groups.number] },
          new Command('echo inserted-' + value),
          new Command('echo run-' + value, true),
          new Open(Uri.parse('https://example.invalid/result/' + value)),
          new Command('echo inserted-' + value),
          new Command('echo one\r\necho two', true),
          new Command('escape\x1b[B'),
          new Command('hidden\u202evalue'),
          new Open(Uri.parse('command:fix.inspect')),
          new Open(Uri.parse('https://user:password@example.invalid')),
        ];
      },
    });
    context.subscriptions.push(registration);
  };
  register();
  context.subscriptions.push(
    commands.registerCommand('fix.inspect', (arg, value, number) => {
      emit({ same: identity === arg, value, number });
    }),
    commands.registerCommand('fix.dispose', () => registration.dispose()),
    commands.registerCommand('fix.register', () => { register(); emit({ registered: true }); }),
    window.registerTerminalQuickFixProvider('test.bottom', {
      provideTerminalQuickFixes({ commandLineMatch: cmd, outputMatch: { regexMatch, outputLines } }) {
        return new Command('echo ' + [cmd[1], outputLines.length, outputLines[0], regexMatch[1]].join('-'), false);
      },
    }),
  );
};
