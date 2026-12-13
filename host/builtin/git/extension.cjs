// Resolve vscode inside this extension's module, after Code OSS has installed
// its loader. The native bridge and this entry share the same provider.
exports.activate = context => require('./provider.cjs').activate(require('vscode'), context);
