const vscode = require('vscode');

exports.activate = context => {
  const greeted = [];
  context.subscriptions.push(
    vscode.commands.registerCommand('tour.hello', name => { greeted.push(name); return greeted; }),
    vscode.commands.registerCommand('tour.ready', () => vscode.commands.executeCommand('setContext', 'tour.isReady', true)),
    vscode.commands.registerCommand('tour.open', () => vscode.commands.executeCommand(
      'workbench.action.openWalkthrough', { category: 'fixture.walkthroughs#start', step: 'speed' }, true)),
  );
};
