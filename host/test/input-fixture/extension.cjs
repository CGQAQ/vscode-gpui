const { commands, window, debug, workspace } = require('vscode');

exports.activate = context => {
  const calls = [];
  let resume;
  context.subscriptions.push(
    commands.registerCommand('input.value', arg => {
      calls.push(arg);
      if (arg?.defer) {
        window.showInformationMessage(JSON.stringify('waiting'));
        return new Promise(resolve => { resume = resolve; });
      }
      if (Array.isArray(arg)) return 'task';
      if (arg?.type === 'inline') return 'debug';
      return arg?.value;
    }),
    commands.registerCommand('input.start', async config => {
      const started = await debug.startDebugging(workspace.workspaceFolders[0], config);
      return window.showInformationMessage(JSON.stringify({ started }));
    }),
    commands.registerCommand('input.calls', () => window.showInformationMessage(JSON.stringify(calls))),
    commands.registerCommand('input.resume', () => resume?.('late')),
  );
};
