const { window, commands } = require('vscode');
exports.activate = context => {
  const channels = [
    window.createOutputChannel('Build', 'javascript'),
    window.createOutputChannel('Tools'),
    window.createOutputChannel('Diagnostics', { log: true }),
  ];
  context.subscriptions.push(...channels, commands.registerCommand('test.output', (index, calls) => {
    for (const [method, ...args] of calls) {
      if (method === 'level') channels[index].info('level ' + channels[index].logLevel);
      else channels[index][method](...args);
    }
  }));
};
