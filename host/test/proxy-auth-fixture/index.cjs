const vscode = require('vscode');
const https = require('node:https');

const ways = {
  fetch: async () => (await fetch('http://page.invalid/')).text(),
  // The page has no certificate, so that the way to it is all there is.
  https: () => new Promise(resolve => https.get('https://page.invalid/', response => resolve(response.statusCode))
    .once('error', error => resolve(error.code))),
};

exports.activate = () => vscode.commands.registerCommand('test.proxyAuth', async (way, count = 1) => {
  const answers = await Promise.all(Array.from({ length: count }, () => ways[way]().catch(error => error.name)));
  return vscode.window.showInformationMessage(JSON.stringify(answers));
});
