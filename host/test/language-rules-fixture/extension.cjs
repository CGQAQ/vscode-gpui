const v = require('vscode');

const configurations = {
  pairs: { autoClosingPairs: [{ open: '[', close: ']', notIn: [v.SyntaxTokenType.String, v.SyntaxTokenType.RegEx] }] },
  enter: {
    onEnterRules: [{
      beforeText: /^\s*- .+$/u, afterText: /^$/, previousLineText: /^#/i,
      action: { indentAction: v.IndentAction.Outdent, appendText: '- ', removeText: 2 },
    }],
  },
  indent: { indentationRules: { increaseIndentPattern: /:$/, decreaseIndentPattern: /^\s*stop/, indentNextLinePattern: /^\s*if/, unIndentedLinePattern: /^#/ } },
  brackets: { brackets: [['{', '}']] },
  words: { wordPattern: /\w+/ },
};

exports.activate = context => {
  const items = new Map();
  context.subscriptions.push(v.commands.registerCommand('test.languageRules', async (name, languageId = 'gpui-rules') => {
    if (items.has(name)) {
      items.get(name).dispose();
      items.delete(name);
    } else {
      const item = v.languages.setLanguageConfiguration(languageId, configurations[name]);
      items.set(name, item);
      context.subscriptions.push(item);
    }
    await v.window.showInformationMessage(JSON.stringify(name));
  }));
};
