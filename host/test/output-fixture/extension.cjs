const { window, commands } = require('vscode');
exports.activate = context => {
  const channels = [
    window.createOutputChannel('Build', 'javascript'),
    window.createOutputChannel('Tools'),
    window.createOutputChannel('Diagnostics', { log: true }),
  ];
  context.subscriptions.push(...channels, commands.registerCommand('test.output', (index, calls) => {
    if (index === 'logger') return runLogger(calls);
    if (index === 'folder') return window.showInformationMessage(JSON.stringify(context.logUri.fsPath));
    for (const [method, ...args] of calls) {
      if (method === 'level') channels[index].info('level ' + channels[index].logLevel);
      else channels[index][method](...args);
    }
  }));
};

async function runLogger(calls) {
  const { Uri, window } = require('vscode');
  const logger = globalThis.testProxy;
  for (const [method, uri, arg] of calls) {
    const resource = Uri.parse(uri);
    if (method === 'register') await logger.$registerLogger({ resource, ...arg });
    else if (method === 'dispose') await logger.$deregisterLogger(resource);
    else if (method === 'log') await logger.$log(resource, arg);
    else if (method === 'flush') await logger.$flush(resource);
    else if (method === 'visible') await logger.$setVisibility(resource, arg);
  }
  await window.showInformationMessage(JSON.stringify('delivered'));
}
