const { languages, Hover } = require('vscode');

exports.activate = context => {
  const say = text => languages.registerHoverProvider('css', { provideHover: () => new Hover(text) });
  context.subscriptions.push(say('one'), say('two'));
};
